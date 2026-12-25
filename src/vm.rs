use crate::bytecode::{Bytecode, ExecutionResult};
use crate::instruction::Instruction;
use crate::opcode::OpCode;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Execution limits to prevent runaway programs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionLimits {
    pub max_steps: u64,
    pub max_time: Duration,
    pub max_stack_depth: usize,
}

impl Default for ExecutionLimits {
    fn default() -> Self {
        ExecutionLimits {
            max_steps: 1_000_000,
            max_time: Duration::from_secs(30),
            max_stack_depth: 1024,
        }
    }
}

/// Live execution metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VmMetrics {
    pub steps_executed: u64,
    pub constraint_checks: u64,
    pub violations: u64,
    pub stack_depth: usize,
    pub memory_slots_used: usize,
    pub elapsed_ms: f64,
    pub instructions_per_sec: f64,
}

/// Reason the VM halted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HaltReason {
    Normal,
    MaxStepsExceeded,
    Timeout,
    StackOverflow,
    StackUnderflow,
    DivisionByZero,
    ConstraintViolation(String),
    InvalidInstruction(String),
}

/// The result of a comparison or logic opcode. "Not a number" stays "not a
/// number", so that `ASSERT` fails on it even after a `NOT`.
fn truth(a: f64, b: f64, f: impl Fn(f64, f64) -> bool) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if f(a, b) {
        1.0
    } else {
        0.0
    }
}

/// A number used as a memory address or a jump target, if it is below `len`.
fn index(x: Option<f64>, len: usize, what: OpCode) -> Result<usize, HaltReason> {
    match x {
        Some(x) if x >= 0.0 && x < len as f64 => Ok(x as usize),
        Some(x) => Err(HaltReason::InvalidInstruction(format!(
            "{what}: {x} out of range"
        ))),
        None => Err(missing(what)),
    }
}

fn missing(what: OpCode) -> HaltReason {
    HaltReason::InvalidInstruction(format!("{what}: no operand"))
}

/// The async-aware FLUX virtual machine.
pub struct Vm {
    stack: Vec<f64>,
    memory: Vec<f64>,
    call_stack: Vec<usize>,
    /// Values given to `push_inputs` for the next run.
    inputs: Vec<f64>,
    inputs_read: usize,
    limits: ExecutionLimits,
    steps: u64,
    constraint_checks: u64,
    violations: u64,
    start: Instant,
    /// Yield to the tokio runtime every N instructions for cooperative scheduling.
    pub yield_every: u64,
}

impl Vm {
    pub fn new(limits: ExecutionLimits) -> Self {
        Vm {
            stack: Vec::with_capacity(256),
            memory: vec![0.0; 256],
            call_stack: Vec::new(),
            inputs: Vec::new(),
            inputs_read: 0,
            limits,
            steps: 0,
            constraint_checks: 0,
            violations: 0,
            start: Instant::now(),
            yield_every: 1024,
        }
    }

    pub fn with_defaults() -> Self {
        Vm::new(ExecutionLimits::default())
    }

    /// Current metrics snapshot.
    pub fn metrics(&self) -> VmMetrics {
        let elapsed = self.start.elapsed().as_secs_f64();
        let elapsed_ms = elapsed * 1000.0;
        VmMetrics {
            steps_executed: self.steps,
            constraint_checks: self.constraint_checks,
            violations: self.violations,
            stack_depth: self.stack.len(),
            memory_slots_used: self.memory.iter().filter(|v| **v != 0.0).count(),
            elapsed_ms,
            instructions_per_sec: if elapsed > 0.0 {
                self.steps as f64 / elapsed
            } else {
                0.0
            },
        }
    }

    /// How many inputs `INPUT` read in the last run.
    pub fn inputs_read(&self) -> usize {
        self.inputs_read
    }

    /// Reset VM state for a new execution, and drop any pending inputs.
    pub fn reset(&mut self) {
        self.inputs.clear();
        self.stack.clear();
        self.memory.iter_mut().for_each(|m| *m = 0.0);
        self.call_stack.clear();
        self.inputs_read = 0;
        self.steps = 0;
        self.constraint_checks = 0;
        self.violations = 0;
        self.start = Instant::now();
    }

    /// Execute a bytecode program asynchronously, yielding to the runtime periodically.
    pub async fn execute(&mut self, bytecode: &Bytecode) -> ExecutionResult {
        // Inputs are for this run only.
        let inputs = std::mem::take(&mut self.inputs);
        self.reset();
        self.inputs = inputs;
        let id = bytecode.id;
        // `None` when the limit is too far off to represent.
        let deadline = self.start.checked_add(self.limits.max_time);
        // They start on the stack, and `INPUT` reads them in order.
        let fits = self.inputs.len() <= self.limits.max_stack_depth;
        if fits {
            self.stack.extend_from_slice(&self.inputs);
        }

        let mut pc: usize = 0;
        let halt_reason = loop {
            if !fits {
                break HaltReason::StackOverflow;
            }
            if pc >= bytecode.instructions.len() {
                break HaltReason::Normal;
            }
            if self.steps >= self.limits.max_steps {
                break HaltReason::MaxStepsExceeded;
            }
            if deadline.is_some_and(|d| Instant::now() > d) {
                break HaltReason::Timeout;
            }

            // Cooperative yield every N steps.
            if self.steps > 0 && self.steps.checked_rem(self.yield_every) == Some(0) {
                tokio::task::yield_now().await;
            }

            let instr = &bytecode.instructions[pc];
            match self.exec_instruction(instr, &mut pc, bytecode.instructions.len()) {
                Ok(should_continue) => {
                    if !should_continue {
                        break HaltReason::Normal;
                    }
                }
                Err(reason) => break reason,
            }
            self.steps += 1;
        };

        self.inputs.clear();

        let elapsed_ms = self.start.elapsed().as_secs_f64() * 1000.0;
        let ips = if elapsed_ms > 0.0 {
            self.steps as f64 / (elapsed_ms / 1000.0)
        } else {
            0.0
        };

        let success = matches!(halt_reason, HaltReason::Normal);
        ExecutionResult {
            bytecode_id: id,
            success,
            final_stack: self.stack.clone(),
            steps_executed: self.steps,
            constraint_checks: self.constraint_checks,
            violations: self.violations,
            elapsed_ms,
            instructions_per_sec: ips,
            error: if success {
                None
            } else {
                Some(format!("{:?}", halt_reason))
            },
        }
    }

    /// Execute a single instruction. Returns Ok(true) to continue, Ok(false) for halt.
    fn exec_instruction(
        &mut self,
        instr: &Instruction,
        pc: &mut usize,
        len: usize,
    ) -> Result<bool, HaltReason> {
        match instr.opcode {
            // ── Stack ────────────────────────────
            OpCode::Push => {
                self.push(instr.operand.ok_or_else(|| missing(instr.opcode))?)?;
            }
            OpCode::Pop => {
                if self.stack.pop().is_none() {
                    return Err(HaltReason::StackUnderflow);
                }
            }
            OpCode::Dup => {
                let v = *self.stack.last().ok_or(HaltReason::StackUnderflow)?;
                self.push(v)?;
            }
            OpCode::Swap => {
                let n = self.stack.len();
                if n < 2 {
                    return Err(HaltReason::StackUnderflow);
                }
                self.stack.swap(n - 1, n - 2);
            }
            OpCode::Load => {
                let idx = index(instr.operand, self.memory.len(), instr.opcode)?;
                self.push(self.memory[idx])?;
            }
            OpCode::Store => {
                let idx = self.pop()?;
                let v = self.pop()?;
                let idx = index(Some(idx), self.memory.len(), instr.opcode)?;
                self.memory[idx] = v;
            }

            // ── Arithmetic ──────────────────────
            OpCode::Add => self.binary_op(|a, b| a + b)?,
            OpCode::Sub => self.binary_op(|a, b| a - b)?,
            OpCode::Mul => self.binary_op(|a, b| a * b)?,
            OpCode::Div | OpCode::Mod => {
                let b = self.pop()?;
                let a = self.pop()?;
                if b == 0.0 {
                    return Err(HaltReason::DivisionByZero);
                }
                self.stack.push(if instr.opcode == OpCode::Div {
                    a / b
                } else {
                    a % b
                });
            }
            OpCode::Neg => {
                let v = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                self.stack.push(-v);
            }

            // ── Comparison ──────────────────────
            OpCode::Eq => self.binary_op(|a, b| truth(a, b, |a, b| a == b))?,
            OpCode::Ne => self.binary_op(|a, b| truth(a, b, |a, b| a != b))?,
            OpCode::Lt => self.binary_op(|a, b| truth(a, b, |a, b| a < b))?,
            OpCode::Le => self.binary_op(|a, b| truth(a, b, |a, b| a <= b))?,
            OpCode::Gt => self.binary_op(|a, b| truth(a, b, |a, b| a > b))?,
            OpCode::Ge => self.binary_op(|a, b| truth(a, b, |a, b| a >= b))?,

            // ── Logic ───────────────────────────
            OpCode::And => self.binary_op(|a, b| truth(a, b, |a, b| a != 0.0 && b != 0.0))?,
            OpCode::Or => self.binary_op(|a, b| truth(a, b, |a, b| a != 0.0 || b != 0.0))?,
            OpCode::Not => {
                let v = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                self.stack.push(truth(v, v, |v, _| v == 0.0));
            }

            // ── Constraint ──────────────────────
            OpCode::Validate => {
                self.constraint_checks += 1;
                // Stack: [value, min, max] → push 1 if valid, 0 if not
                let max = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let min = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let val = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let valid = val >= min && val <= max;
                if !valid {
                    self.violations += 1;
                }
                self.stack
                    .push(if val.is_nan() || min.is_nan() || max.is_nan() {
                        f64::NAN
                    } else {
                        f64::from(u8::from(valid))
                    });
            }
            OpCode::Assert => {
                self.constraint_checks += 1;
                let cond = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                if cond == 0.0 || cond.is_nan() {
                    self.violations += 1;
                    return Err(HaltReason::ConstraintViolation("assertion failed".into()));
                }
            }
            OpCode::Tolerance => {
                self.constraint_checks += 1;
                // Stack: [value, expected, tolerance] → push 1 if within tol
                let tol = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let exp = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let val = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let off = (val - exp).abs();
                let ok = off <= tol;
                if !ok {
                    self.violations += 1;
                }
                self.stack.push(if off.is_nan() || tol.is_nan() {
                    f64::NAN
                } else {
                    f64::from(u8::from(ok))
                });
            }
            OpCode::Clamp => {
                // Stack: [value, min, max] → push clamped value
                let max = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let min = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                let val = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
                // `f64::clamp` panics on NaN or reversed bounds.
                let clamped = if val.is_nan() || min.is_nan() || max.is_nan() {
                    f64::NAN
                } else if min > max {
                    return Err(HaltReason::InvalidInstruction(format!(
                        "CLAMP: min {min} is above max {max}"
                    )));
                } else {
                    val.clamp(min, max)
                };
                self.stack.push(clamped);
            }

            // ── Control flow ────────────────────
            OpCode::Jump => {
                *pc = index(instr.operand, len, instr.opcode)?;
                return Ok(true);
            }
            OpCode::JumpIf => {
                let cond = self.pop()?;
                if cond.is_nan() {
                    // Neither branch is safe to take.
                    self.violations += 1;
                    return Err(HaltReason::ConstraintViolation(
                        "JUMP_IF on not-a-number".into(),
                    ));
                }
                if cond != 0.0 {
                    *pc = index(instr.operand, len, instr.opcode)?;
                    return Ok(true);
                }
            }
            OpCode::Call => {
                let target = index(instr.operand, len, instr.opcode)?;
                if self.call_stack.len() >= self.limits.max_stack_depth {
                    return Err(HaltReason::StackOverflow);
                }
                self.call_stack.push(*pc + 1);
                *pc = target;
                return Ok(true);
            }
            OpCode::Ret => {
                match self.call_stack.pop() {
                    Some(ret_pc) => {
                        *pc = ret_pc;
                        return Ok(true);
                    }
                    None => return Ok(false), // top-level return = halt
                }
            }
            OpCode::Halt => return Ok(false),

            // ── I/O (no-op in edge VM — handled at pipeline level) ──
            OpCode::Input => {
                let v = match instr.operand {
                    Some(v) => v,
                    None => {
                        let v = *self.inputs.get(self.inputs_read).ok_or_else(|| {
                            HaltReason::InvalidInstruction("INPUT: no input left".into())
                        })?;
                        self.inputs_read += 1;
                        v
                    }
                };
                self.push(v)?;
            }
            OpCode::Output => {
                // Pop and discard.
                self.pop()?;
            }

            // ── Extended ────────────────────────
            OpCode::Sync => {
                // No-op marker for sync points in the pipeline.
            }
            OpCode::Nop => {}
        }

        *pc += 1;
        Ok(true)
    }

    fn push(&mut self, v: f64) -> Result<(), HaltReason> {
        if self.stack.len() >= self.limits.max_stack_depth {
            return Err(HaltReason::StackOverflow);
        }
        self.stack.push(v);
        Ok(())
    }

    fn pop(&mut self) -> Result<f64, HaltReason> {
        self.stack.pop().ok_or(HaltReason::StackUnderflow)
    }

    fn binary_op<F: Fn(f64, f64) -> f64>(&mut self, op: F) -> Result<(), HaltReason> {
        let b = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
        let a = self.stack.pop().ok_or(HaltReason::StackUnderflow)?;
        self.stack.push(op(a, b));
        Ok(())
    }

    /// Push values onto the stack (for injecting sensor data). The next run
    /// starts with them on the stack, and `INPUT` reads them in order.
    pub fn push_inputs(&mut self, values: &[f64]) {
        self.inputs.extend_from_slice(values);
        self.stack.extend_from_slice(values);
    }

    /// Drain the stack.
    pub fn drain_stack(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.stack)
    }
}

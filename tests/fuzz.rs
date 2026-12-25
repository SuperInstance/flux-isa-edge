//! Random programs and random bytes through the decoder and the VM. Nothing
//! may panic, and a run can never pass its step or stack limit.
//! The generator is seeded, so a failure repeats.

use flux_isa_edge::bytecode::Bytecode;
use flux_isa_edge::opcode::OpCode;
use flux_isa_edge::vm::{ExecutionLimits, Vm};

const PROGRAMS: u32 = 300_000;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> usize {
        (self.next() % n) as usize
    }

    fn operand(&mut self) -> f64 {
        const SPECIAL: [f64; 9] = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            f64::MAX,
            f64::MIN_POSITIVE,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        match self.below(3) {
            0 => f64::from_bits(self.next()),
            1 => SPECIAL[self.below(SPECIAL.len() as u64)],
            _ => self.below(20) as f64 - 5.0,
        }
    }

    /// A wire-format program, sometimes damaged.
    fn program(&mut self) -> Vec<u8> {
        let count = if self.below(20) == 0 {
            self.below(200)
        } else {
            self.below(16)
        };
        let all = OpCode::all();
        let mut buf = Vec::new();
        for _ in 0..count {
            // Push often, or most programs underflow on the first instruction.
            let op = if self.below(5) < 2 {
                OpCode::Push
            } else {
                all[self.below(all.len() as u64)]
            };
            let needs = matches!(
                op,
                OpCode::Push | OpCode::Load | OpCode::Jump | OpCode::JumpIf | OpCode::Call
            );
            // Now and then the operand is missing, or extra.
            let flag = needs != (self.below(20) == 0);
            buf.extend([op.byte(), u8::from(flag)]);
            if flag {
                buf.extend(self.operand().to_le_bytes());
            }
        }
        if !buf.is_empty() && self.below(5) == 0 {
            for _ in 0..=self.below(4) {
                let at = self.below(buf.len() as u64);
                buf[at] = self.next() as u8;
            }
            if self.below(2) == 0 {
                buf.truncate(self.below(buf.len() as u64 + 1));
            }
        }
        buf
    }
}

fn limits() -> ExecutionLimits {
    ExecutionLimits {
        max_steps: 500,
        max_stack_depth: 64,
        ..Default::default()
    }
}

#[tokio::test]
async fn random_programs_never_panic() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut vm = Vm::new(limits());
    let (mut decoded, mut finished) = (0, 0);

    for _ in 0..PROGRAMS {
        let buf = rng.program();
        let Some(program) = Bytecode::decode(&buf) else {
            continue;
        };
        decoded += 1;
        let inputs: Vec<f64> = (0..rng.below(4)).map(|_| rng.operand()).collect();
        vm.push_inputs(&inputs);
        vm.yield_every = rng.below(3) as u64;
        let result = vm.execute(&program).await;
        finished += u32::from(result.success);
        assert!(result.steps_executed <= 500);
        assert!(result.final_stack.len() <= 64);
    }

    println!("programs={PROGRAMS} decoded={decoded} ran_to_end={finished}");
    assert!(decoded > PROGRAMS / 2 && finished > PROGRAMS / 20);
}

#[tokio::test]
async fn random_noise_never_panics() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut vm = Vm::new(limits());
    let mut decoded = 0;
    for _ in 0..PROGRAMS {
        let buf: Vec<u8> = (0..rng.below(80)).map(|_| rng.next() as u8).collect();
        if let Some(program) = Bytecode::decode(&buf) {
            decoded += 1;
            vm.execute(&program).await;
        }
    }
    println!("noise={PROGRAMS} decoded={decoded}");
}

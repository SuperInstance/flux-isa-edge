//! Broken sensors and malformed programs are errors.

use flux_isa_edge::bytecode::{Bytecode, ExecutionResult};
use flux_isa_edge::instruction::Instruction;
use flux_isa_edge::opcode::OpCode as Op;
use flux_isa_edge::vm::{ExecutionLimits, Vm};
use std::time::Duration;

fn op(o: Op) -> Instruction {
    Instruction::new(o)
}

fn with(o: Op, x: f64) -> Instruction {
    Instruction::with_operand(o, x)
}

fn push(x: f64) -> Instruction {
    with(Op::Push, x)
}

async fn run(program: Vec<Instruction>) -> ExecutionResult {
    Vm::with_defaults().execute(&Bytecode::new(program)).await
}

/// A broken sensor gives "not a number". No constraint may call that met.
#[tokio::test]
async fn assert_fails_on_not_a_number() {
    let r = run(vec![push(f64::NAN), op(Op::Assert)]).await;
    assert!(!r.success);
    assert_eq!(r.violations, 1);
}

/// Nothing may turn "not a number" back into "true".
#[tokio::test]
async fn no_opcode_turns_not_a_number_into_a_pass() {
    let nan = f64::NAN;
    let mut programs = Vec::new();
    for o in [
        Op::Eq,
        Op::Ne,
        Op::Lt,
        Op::Le,
        Op::Gt,
        Op::Ge,
        Op::And,
        Op::Or,
    ] {
        programs.push((o, vec![push(nan), push(1.0), op(o)]));
        programs.push((o, vec![push(1.0), push(nan), op(o)]));
    }
    programs.push((Op::Not, vec![push(nan), op(Op::Not)]));
    for o in [Op::Validate, Op::Tolerance] {
        for at in 0..3 {
            let mut args = [1.0, 0.0, 2.0];
            args[at] = nan;
            let mut p: Vec<_> = args.iter().map(|&x| push(x)).collect();
            p.push(op(o));
            programs.push((o, p));
        }
    }
    let mut passed = Vec::new();
    for (o, program) in programs {
        for negate in [false, true] {
            let mut p = program.clone();
            if negate {
                p.push(op(Op::Not));
            }
            p.push(op(Op::Assert));
            if run(p).await.success {
                passed.push(format!("{o} negate={negate}"));
            }
        }
    }
    assert!(passed.is_empty(), "passed on NaN: {passed:?}");
}

#[tokio::test]
async fn clamp_with_bad_bounds_is_handled() {
    for (min, max) in [(2.0, 1.0), (f64::NAN, 1.0), (0.0, f64::NAN)] {
        let r = run(vec![
            push(5.0),
            push(min),
            push(max),
            op(Op::Clamp),
            op(Op::Assert),
        ])
        .await;
        assert!(!r.success, "CLAMP {min} {max}");
    }
}

#[tokio::test]
async fn bad_addresses_and_targets_are_errors() {
    for x in [f64::NAN, -1.0, f64::INFINITY, 99999.0] {
        let load = run(vec![with(Op::Load, x)]).await;
        assert!(!load.success, "LOAD {x}");
        let store = run(vec![push(1.0), push(x), op(Op::Store)]).await;
        assert!(!store.success, "STORE {x}");
        for o in [Op::Jump, Op::Call, Op::JumpIf] {
            let r = run(vec![push(1.0), with(o, x), op(Op::Halt)]).await;
            assert!(!r.success, "{o} {x}");
        }
    }
    let r = run(vec![push(f64::NAN), with(Op::JumpIf, 2.0), op(Op::Halt)]).await;
    assert!(!r.success, "JUMP_IF on NaN");
}

#[tokio::test]
async fn missing_operands_and_values_are_errors() {
    for o in [Op::Push, Op::Load, Op::Jump, Op::Call, Op::Input] {
        assert!(!run(vec![op(o), op(Op::Halt)]).await.success, "{o}");
    }
    assert!(!run(vec![op(Op::Output)]).await.success, "OUTPUT");
}

#[tokio::test]
async fn every_way_to_push_respects_the_stack_limit() {
    for grow in [push(1.0), with(Op::Load, 0.0), with(Op::Input, 1.0)] {
        let limits = ExecutionLimits {
            max_stack_depth: 4,
            max_steps: 100,
            ..Default::default()
        };
        let program = Bytecode::new(vec![grow.clone(), with(Op::Jump, 0.0)]);
        let r = Vm::new(limits).execute(&program).await;
        assert_eq!(r.error.as_deref(), Some("StackOverflow"), "{}", grow);
        assert_eq!(r.final_stack.len(), 4);
    }
}

#[tokio::test]
async fn the_call_stack_is_limited() {
    let r = run(vec![with(Op::Call, 0.0)]).await;
    assert_eq!(r.error.as_deref(), Some("StackOverflow"));
}

#[tokio::test]
async fn extreme_settings_do_not_panic() {
    let limits = ExecutionLimits {
        max_time: Duration::MAX,
        ..Default::default()
    };
    let program = Bytecode::new(vec![op(Op::Nop), op(Op::Nop)]);
    assert!(Vm::new(limits).execute(&program).await.success);
    let mut vm = Vm::with_defaults();
    vm.yield_every = 0;
    assert!(vm.execute(&program).await.success);
}

#[tokio::test]
async fn inputs_reach_the_program() {
    let mut vm = Vm::with_defaults();
    vm.push_inputs(&[3.0, 4.0]);
    let program = Bytecode::new(vec![op(Op::Input), op(Op::Input), op(Op::Add)]);
    let r = vm.execute(&program).await;
    assert_eq!(r.final_stack, [3.0, 4.0, 7.0]);
    // Used once. The next run must not see old readings.
    let again = vm.execute(&program).await;
    assert!(!again.success);
}

#[test]
fn decode_rejects_a_bad_operand_flag() {
    assert!(Bytecode::decode(&[0x54, 2, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
}

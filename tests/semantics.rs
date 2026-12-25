//! What each of the 34 opcodes means, including on NaN and the infinities.

use flux_isa_edge::bytecode::{Bytecode, ExecutionResult};
use flux_isa_edge::instruction::Instruction;
use flux_isa_edge::opcode::OpCode as Op;
use flux_isa_edge::vm::Vm;

const NAN: f64 = f64::NAN;
const INF: f64 = f64::INFINITY;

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

/// Push `inputs`, run `o`, and compare the stack, with NaN equal to NaN.
async fn check(inputs: &[f64], o: Op, want: &[f64]) {
    let mut program: Vec<_> = inputs.iter().map(|&x| push(x)).collect();
    program.push(op(o));
    let r = run(program).await;
    assert!(r.success, "{o} {inputs:?}: {:?}", r.error);
    let got = r.final_stack;
    let same = got.len() == want.len()
        && got
            .iter()
            .zip(want)
            .all(|(g, w)| g == w || (g.is_nan() && w.is_nan()));
    assert!(same, "{o} {inputs:?}: got {got:?}, want {want:?}");
}

async fn fails(program: Vec<Instruction>, reason: &str) {
    let r = run(program).await;
    let error = r.error.unwrap_or_default();
    assert!(error.contains(reason), "{error:?} is not {reason}");
}

#[tokio::test]
async fn stack() {
    check(&[], Op::Nop, &[]).await;
    check(&[1.0], Op::Sync, &[1.0]).await;
    check(&[1.0], Op::Pop, &[]).await;
    check(&[1.0], Op::Dup, &[1.0, 1.0]).await;
    check(&[1.0, 2.0], Op::Swap, &[2.0, 1.0]).await;
    check(&[NAN], Op::Dup, &[NAN, NAN]).await;
    // STORE takes the address from the top, then the value. LOAD has it built in.
    let r = run(vec![
        push(8.0),
        push(3.0),
        op(Op::Store),
        with(Op::Load, 3.0),
    ])
    .await;
    assert_eq!(r.final_stack, [8.0]);
    for (o, short) in [(Op::Pop, 0), (Op::Dup, 0), (Op::Swap, 1), (Op::Store, 1)] {
        let mut program = vec![push(1.0); short];
        program.push(op(o));
        fails(program, "StackUnderflow").await;
    }
}

#[tokio::test]
async fn arithmetic() {
    check(&[7.0, 2.0], Op::Add, &[9.0]).await;
    check(&[7.0, 2.0], Op::Sub, &[5.0]).await;
    check(&[7.0, 2.0], Op::Mul, &[14.0]).await;
    check(&[7.0, 2.0], Op::Div, &[3.5]).await;
    check(&[-7.0, 2.0], Op::Mod, &[-1.0]).await;
    check(&[7.0], Op::Neg, &[-7.0]).await;
    check(&[INF, INF], Op::Sub, &[NAN]).await;
    check(&[0.0, INF], Op::Mul, &[NAN]).await;
    check(&[INF, INF], Op::Div, &[NAN]).await;
    check(&[1.0, INF], Op::Div, &[0.0]).await;
    check(&[INF, 2.0], Op::Mod, &[NAN]).await;
    for o in [Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Mod] {
        check(&[NAN, 1.0], o, &[NAN]).await;
        check(&[1.0, NAN], o, &[NAN]).await;
    }
    for o in [Op::Div, Op::Mod] {
        for zero in [0.0, -0.0] {
            fails(vec![push(1.0), push(zero), op(o)], "DivisionByZero").await;
        }
    }
}

#[tokio::test]
async fn logic() {
    for (a, b) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
        let (p, q) = (a != 0.0, b != 0.0);
        check(&[a, b], Op::And, &[f64::from(u8::from(p && q))]).await;
        check(&[a, b], Op::Or, &[f64::from(u8::from(p || q))]).await;
    }
    check(&[0.0], Op::Not, &[1.0]).await;
    check(&[INF], Op::Not, &[0.0]).await;
    check(&[NAN], Op::Not, &[NAN]).await;
    check(&[1.0, NAN], Op::And, &[NAN]).await;
    check(&[NAN, 1.0], Op::Or, &[NAN]).await;
}

#[tokio::test]
async fn comparison() {
    // (a, b) then EQ NE LT LE GT GE of "a ? b".
    let ops = [Op::Eq, Op::Ne, Op::Lt, Op::Le, Op::Gt, Op::Ge];
    for (a, b, want) in [
        (1.0, 2.0, [0.0, 1.0, 1.0, 1.0, 0.0, 0.0]),
        (2.0, 2.0, [1.0, 0.0, 0.0, 1.0, 0.0, 1.0]),
        (INF, INF, [1.0, 0.0, 0.0, 1.0, 0.0, 1.0]),
        (-INF, INF, [0.0, 1.0, 1.0, 1.0, 0.0, 0.0]),
        (NAN, 1.0, [NAN; 6]),
        (1.0, NAN, [NAN; 6]),
        (NAN, NAN, [NAN; 6]),
    ] {
        for (o, w) in ops.into_iter().zip(want) {
            check(&[a, b], o, &[w]).await;
        }
    }
}

#[tokio::test]
async fn constraints() {
    // (value, min, max) then whether VALIDATE accepts. The ends are inside.
    for (args, want) in [
        ([5.0, 0.0, 10.0], 1.0),
        ([0.0, 0.0, 10.0], 1.0),
        ([10.0, 0.0, 10.0], 1.0),
        ([11.0, 0.0, 10.0], 0.0),
        ([5.0, 10.0, 0.0], 0.0),
        ([INF, 0.0, 10.0], 0.0),
        ([INF, 0.0, INF], 1.0),
        ([NAN, 0.0, 10.0], NAN),
        ([5.0, NAN, 10.0], NAN),
        ([5.0, 0.0, NAN], NAN),
    ] {
        check(&args, Op::Validate, &[want]).await;
    }
    // (value, expected, tolerance).
    for (args, want) in [
        ([10.5, 10.0, 0.5], 1.0),
        ([11.0, 10.0, 0.5], 0.0),
        ([10.0, 10.0, -1.0], 0.0),
        ([1e9, 0.0, INF], 1.0),
        ([INF, 0.0, 1.0], 0.0),
        // inf - inf is not a number.
        ([INF, INF, 1.0], NAN),
        ([NAN, 0.0, 1.0], NAN),
        ([0.0, NAN, 1.0], NAN),
        ([0.0, 0.0, NAN], NAN),
    ] {
        check(&args, Op::Tolerance, &[want]).await;
    }
    // (value, min, max). An infinite reading is clamped to the bound.
    check(&[15.0, 0.0, 10.0], Op::Clamp, &[10.0]).await;
    check(&[-INF, 0.0, 10.0], Op::Clamp, &[0.0]).await;
    check(&[INF, 0.0, INF], Op::Clamp, &[INF]).await;
    check(&[NAN, 0.0, 10.0], Op::Clamp, &[NAN]).await;
    fails(
        vec![push(1.0), push(2.0), push(0.0), op(Op::Clamp)],
        "CLAMP",
    )
    .await;
    for met in [1.0, -1.0, INF] {
        check(&[met], Op::Assert, &[]).await;
    }
    for unmet in [0.0, -0.0, NAN] {
        fails(vec![push(unmet), op(Op::Assert)], "assertion").await;
    }
}

#[tokio::test]
async fn control() {
    let jumped = run(vec![with(Op::Jump, 2.0), push(1.0), push(2.0)]).await;
    assert_eq!(jumped.final_stack, [2.0]);
    for (cond, want) in [(1.0, vec![2.0]), (0.0, vec![1.0, 2.0])] {
        let r = run(vec![
            push(cond),
            with(Op::JumpIf, 3.0),
            push(1.0),
            push(2.0),
        ])
        .await;
        assert_eq!(r.final_stack, want, "JUMP_IF {cond}");
    }
    let called = run(vec![
        with(Op::Call, 3.0),
        push(2.0),
        op(Op::Halt),
        push(1.0),
        op(Op::Ret),
    ])
    .await;
    assert_eq!(called.final_stack, [1.0, 2.0]);
    for o in [Op::Halt, Op::Ret] {
        assert!(run(vec![op(o), push(1.0)]).await.final_stack.is_empty());
    }
    fails(vec![with(Op::Jump, 1.0)], "JUMP").await;
}

#[tokio::test]
async fn input_output() {
    let given = run(vec![with(Op::Input, 4.0)]).await;
    assert_eq!(given.final_stack, [4.0]);
    fails(vec![op(Op::Input)], "INPUT").await;
    check(&[1.0, 2.0], Op::Output, &[1.0]).await;
}

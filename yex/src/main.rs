#![warn(clippy::pedantic)]
use rustyline::Editor;
use std::{
    env::args,
    fs::{self, File},
    process::exit,
};
use vm::{OpCode, OpCodeMetadata, VirtualMachine};

fn eval_file(file: &str) {
    let Ok(file) = fs::read_to_string(file) else {
        eprintln!("error reading {file}");
        exit(1);
    };

    let (bt, ct) = match front::parse(file, vec![]) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("{e}");
            exit(1);
        }
    };

    let mut vm = VirtualMachine::default();

    vm.set_consts(ct);
    if let Err(e) = vm.run(bt) {
        eprintln!("{e}");
        exit(1);
    }
}

fn patch_bytecode(ops: &mut [OpCodeMetadata], old_len: usize) {
    for op in ops.iter_mut() {
        if let OpCode::Push(idx) = &mut op.opcode {
            *idx += old_len;
        }
    }
}

fn start(args: impl Iterator<Item = String>) -> i32 {
    let mut repl = Editor::<()>::new();

    let path = format!("{}/.yex_history", std::env::var("HOME").unwrap());
    if repl.load_history(&path).is_err() {
        File::create(&path).ok();
        repl.load_history(&path).ok();
    }

    if args.size_hint().0 > 1 {
        for args in args.skip(1) {
            eval_file(&args);
        }
        return 0;
    }

    let mut vm = VirtualMachine::default();

    loop {
        let line = if let Ok(str) = repl.readline("repl>  ") {
            str.trim().to_string()
        } else {
            repl.save_history(&path).ok();
            return 0;
        };

        if line.is_empty() || line.starts_with("//") {
            continue;
        }

        repl.add_history_entry(&line);
        let mut constants = vec![];

        if line.starts_with("def") || line.starts_with("let") || line.starts_with("type") {
            match front::parse(line, constants.clone()) {
                Ok((bt, ct)) => {
                    constants.extend(ct.clone());
                    vm.constants.extend(ct);
                    vm.run(bt).unwrap_or_else(|e| println!("{e}"));
                    println!("{}", vm.pop_last());
                }
                Err(err) => {
                    eprintln!("{err}");
                }
            }
        } else {
            match front::parse_expr(line, constants.clone()) {
                Ok((mut bt, ct)) => {
                    constants.extend(ct.clone());
                    vm.constants.extend(ct);
                    vm.run(bt).unwrap_or_else(|e| println!("{e}"));
                    println!("{}", vm.pop_last());
                }
                Err(err) => {
                    eprintln!("{err}");
                }
            }
        }
        vm.reset();
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn test_yex_file() {
    use std::path::Path;
    if Path::new("../tests.yex").exists() {
        let args = vec![String::new(), String::from("../tests.yex")].into_iter();
        assert_eq!(start(args), 0);
    } else {
        eprintln!("can't find ./tests.yex, so not running it.");
    }
}

fn main() {
    exit(start(args()));
}

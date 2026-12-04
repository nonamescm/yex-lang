use std::fmt::Write;

use crate::{
    Fn, OpCode, OpCodeMetadata, VirtualMachine, debug, error::InterpretResult, gc::GcRef, literal::{TryGet, Value, nil},
};

use super::List;

pub fn rev(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let xs: List = args[0].get()?;
    Ok(Value::List(xs.rev()))
}

pub fn map(vm: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let vm = unsafe { &mut *vm };
    let xs: List = args[1].get()?;
    let fun: Fn = args[0].get()?;

    debug!("CALLED List.map with Args = [{:#?}]", &args);

    let root_base = vm.shared_roots.len();

    let result = (|| {
        let mut acc = List::new();

        for it in xs.iter() {
            debug!("vm.shared_roots :: {:#?}", vm.shared_roots);
            vm.push(it);
            vm.push(Value::Fn(fun));

            debug!("CALLING function = {:#?}\nwith List.map Args = {:#?}", &fun, &args);

            vm.run_until(
                GcRef::from_vec(vec![OpCodeMetadata::new_empty(OpCode::Call(1))]),
                vm.frames.len(),
            )?;

            let value = vm.pop();

            acc = acc.prepend(value);

            if vm.shared_roots.len() == root_base {
                vm.shared_roots.push(Value::List(acc));
            } else {
                vm.shared_roots[root_base] = Value::List(acc);
            }
        }

        Ok(Value::List(acc.rev()))
    })();

    vm.shared_roots.truncate(root_base);
    result
}

pub fn fold(vm: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let vm = unsafe { &mut *vm };

    let xs: List = args[2].get()?;
    let mut acc = args[1];
    let fun = args[0];

    let root_base = vm.shared_roots.len();
    vm.shared_roots.push(acc);

    let result = (|| {
        for it in &xs {
            vm.push(acc);
            vm.push(it);
            vm.push(fun);

            vm.run_until(
                GcRef::from_vec(vec![OpCodeMetadata::new_empty(OpCode::Call(2))]),
                vm.frames.len(),
            )?;

            acc = vm.pop();

            vm.shared_roots[root_base] = acc;
        }

        Ok(acc)
    })();

    vm.shared_roots.truncate(root_base);
    result
}

pub fn filter(vm: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let vm = unsafe { &mut *vm };

    let xs: List = args[1].get()?;
    let fun = args[0];

    let root_base = vm.shared_roots.len();
    let mut ys = List::new();

    vm.shared_roots.push(Value::List(ys));

    let result = (|| {
        for x in &xs {
            vm.push(x);
            vm.push(fun);

            vm.run_until(
                GcRef::from_vec(vec![OpCodeMetadata::new_empty(OpCode::Call(1))]),
                vm.frames.len(),
            )?;

            if vm.pop().to_bool() {
                ys = ys.prepend(x);

                vm.shared_roots[root_base] = Value::List(ys);
            }
        }

        Ok(Value::List(ys.rev()))
    })();

    vm.shared_roots.truncate(root_base);
    result
}

pub fn find(vm: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let vm = unsafe { &mut *vm };

    let xs: List = args[1].get()?;
    let fun = args[0];

    let root_base = vm.shared_roots.len();

    let result = (|| {
        for x in &xs {
            vm.push(x);
            vm.push(fun);

            vm.run_until(
                GcRef::from_vec(vec![OpCodeMetadata::new_empty(OpCode::Call(1))]),
                vm.frames.len(),
            )?;

            if vm.pop().to_bool() {
                return Ok(x);
            }
        }

        Ok(nil())
    })();

    vm.shared_roots.truncate(root_base);
    result
}

pub fn head(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let xs: List = args[0].get()?;
    Ok(xs.head().unwrap_or(Value::Nil))
}

pub fn tail(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    args[0].get().map(|xs: List| xs.tail().into())
}

pub fn get(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let xs: List = args[1].get()?;
    let n: usize = args[0].get()?;

    Ok(xs.index(n))
}

pub fn drop(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let xs: List = args[1].get()?;
    let n: usize = args[0].get()?;

    Ok(xs.drop(n).into())
}

pub fn join(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let xs: List = args[1].get()?;
    let sep: String = args[0].get()?;

    Ok(xs.join(&sep).into())
}

pub fn len(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let xs: List = args[0].get()?;

    Ok((xs.len() as f64).into())
}

pub fn show(vm: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let xs: List = args[0].get()?;

    let mut s = String::from('[');

    for x in &xs {
        write!(s, "{}, ", super::super::show(vm, vec![x])?).unwrap();
    }

    if !xs.is_empty() {
        s.pop();
        s.pop();
    }

    s.push(']');

    Ok(s.into())
}

pub fn to_list(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    Ok(args[0])
}

pub fn new(_: *mut VirtualMachine, _: Vec<Value>) -> InterpretResult<Value> {
    Ok(List::new().into())
}

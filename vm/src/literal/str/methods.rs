use crate::{
    List, Value, VirtualMachine,
    error::InterpretResult,
    gc::GcRef,
    literal::{TryGet, nil},
};

pub fn get(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let string: String = args[1].get()?;
    let index: usize = args[0].get()?;

    let char = string
        .chars()
        .nth(index)
        .map_or_else(nil, |c| c.to_string().into());
    Ok(char)
}

pub fn split(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let string: String = args[1].get()?;
    let separator: String = args[0].get()?;

    let list: List = string
        .split(&separator)
        .map(|str| str.to_owned().into())
        .collect();

    Ok(list.rev().into())
}

pub fn len(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let str: String = args[0].get()?;

    Ok((str.len() as f64).into())
}

pub fn chars(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    let str: String = args[0].get()?;
    let iter = str.chars().map(Value::Char);

    Ok(iter.rev().collect::<List>().into())
}

pub fn new(_: *mut VirtualMachine, _: Vec<Value>) -> InterpretResult<Value> {
    Ok(Value::Str(GcRef::new(String::new())))
}

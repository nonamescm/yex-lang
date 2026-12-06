pub mod methods;
pub mod userdata;

use std::fmt::{Debug, Display};

use crate::{EnvTable, Symbol, Value, gc::GcRef};
use dlopen::wrapper::{Container, WrapperApi};
use dlopen_derive::WrapperApi;

#[derive(WrapperApi)]
pub struct Api {
    init: fn() -> EnvTable,
}

#[derive(Clone)]
pub struct Ffi {
    module: GcRef<Container<Api>>,
    table: Option<EnvTable>,
    path: String,
}

impl Ffi {
    /// Open a external library
    /// # SAFETY:
    ///   This depends on safety of `dlopen`.
    pub(crate) unsafe fn open(_path: String) -> Result<Self, dlopen::Error> {
        todo!()
        // let _module: Container<Api> = unsafe { Container::load(&path)? };
        // Ok(Self {
        //     module: unreachable!(),
        //     table: None,
        //     path,
        // })
    }

    pub fn get(&mut self, val: &Symbol) -> Option<Value> {
        let table = self.table.get_or_insert(self.module.init());
        table.get(val)
    }
}

impl Debug for Ffi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FFI {{ path: {}, module: ?? }}", self.path)
    }
}

impl Display for Ffi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{}>", self.path)
    }
}

impl PartialEq for Ffi {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}

use core::fmt;
use std::{
    alloc::{self, Layout},
    fmt::Debug,
    ops::Deref,
    ptr::{self, NonNull, null_mut},
};

use crate::debug;

pub static mut GC: Gc = Gc::new();

#[derive(Debug)]
pub struct Gc {
    root: *mut GcRoot,
    size: usize,
    threshold: usize,
}

impl Default for Gc {
    fn default() -> Self {
        Self::new()
    }
}

impl Gc {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            root: null_mut(),
            size: 0,
            threshold: 2usize.pow(10),
        }
    }

    pub fn should_collect(&self) -> bool {
        self.size >= self.threshold
    }

    fn register(&mut self, ptr: *mut u8, layout: Layout) -> *mut GcRoot {
        unsafe {
            let root_layout = Layout::new::<GcRoot>();
            let root: *mut GcRoot = alloc::alloc(root_layout).cast::<GcRoot>();
            if root.is_null() {
                alloc::handle_alloc_error(layout);
            }
            root.write(GcRoot::new(ptr, layout));
            (*root).next = self.root;
            self.root = root;

            self.size += layout.size();
            self.size += root_layout.size();

            root
        }
    }

    pub fn allocate_vec<T>(&mut self, v: Vec<T>) -> *mut GcRoot {
        let length = v.len();

        let layout = Layout::array::<T>(length).unwrap();

        let ptr = unsafe {
            if layout.size() != 0 {
                alloc::alloc(layout).cast::<T>()
            } else {
                ptr::dangling_mut()
            }
        };

        if ptr.is_null() {
            alloc::handle_alloc_error(layout);
        }

        for (i, value) in v.into_iter().enumerate() {
            unsafe {
                ptr.add(i).write(value);
            }
        }
        self.register(ptr.cast(), layout)
    }

    pub fn alloc<T: Debug>(&mut self, value: T) -> *mut GcRoot {
        unsafe {
            let layout = Layout::new::<T>();

            let ptr = alloc::alloc(layout).cast::<T>();

            if ptr.is_null() {
                alloc::handle_alloc_error(layout);
            }

            debug!(
                "GC TRY ALLOC: ptr={ptr:p}, size={}, type={},  value={:?}",
                layout.size(),
                std::any::type_name::<T>(),
                value,
            );

            ptr.write(value);

            let res = self.register(ptr.cast::<u8>(), layout);

            debug!(
                "GC ALLOC: ptr={ptr:p}, type={}, self.size={}, self.threshold={}",
                std::any::type_name::<T>(),
                self.size,
                self.threshold
            );

            res
        }
    }

    pub fn sweep(&mut self) {
        let mut prev: *mut GcRoot = null_mut();
        let mut root = self.root;

        while !root.is_null() {
            unsafe {
                let next = (*root).next;

                if (*root).seen {
                    debug!("GC KEEP :: {:#?}", root);
                    (*root).seen = false;
                    prev = root;
                } else {
                    debug!(
                        "SWEEP root={:p}, ptr={:p}, seen={}",
                        root,
                        (*root).ptr,
                        (*root).seen
                    );

                    if prev.is_null() {
                        self.root = next;
                    } else {
                        (*prev).next = next;
                    }

                    let layout = (*root).layout;
                    let ptr = (*root).ptr;

                    if layout.size() != 0 {
                        alloc::dealloc(ptr, layout);
                        self.size -= layout.size();
                    }
                    let root_layout = Layout::new::<GcRoot>();
                    alloc::dealloc(root.cast(), root_layout);
                    self.size -= root_layout.size();
                }

                root = next;
            }
        }
        self.threshold = (self.size * 2).max(1024 * 1024);
        debug!(self.threshold, self.size);
    }
}

#[derive(Debug, Copy, Clone)]
pub struct GcRoot {
    pub ptr: *mut u8,
    pub layout: Layout,
    pub next: *mut GcRoot,
    pub seen: bool,
}

impl GcRoot {
    pub fn new(ptr: *mut u8, layout: Layout) -> Self {
        Self {
            ptr,
            layout,
            next: null_mut(),
            seen: false,
        }
    }
}

pub struct GcRef<T: ?Sized> {
    pub inner: NonNull<T>,
    root: *mut GcRoot,
}

impl<T: Sized + Debug> Debug for GcRef<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GcRef")
            .field("inner", &self.inner)
            .field("root", &self.root)
            .field("value", &**self)
            .finish()
    }
}

impl<T: Debug> Debug for GcRef<[T]> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GcRef")
            .field("inner", &self.inner)
            .field("root", &self.root)
            .field("value", &self.as_ref())
            .finish()
    }
}

impl<T: PartialEq + ?Sized> PartialEq for GcRef<T> {
    fn eq(&self, other: &Self) -> bool {
        unsafe { self.inner.as_ref() == other.inner.as_ref() }
    }
}

impl<T: ?Sized> Clone for GcRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized> Copy for GcRef<T> {}

impl<T: Debug> GcRef<T> {
    #[must_use]
    pub fn from_vec(v: Vec<T>) -> GcRef<[T]> {
        unsafe {
            let len = v.len();
            let root = GC.allocate_vec(v);
            let result = GcRef {
                inner: NonNull::slice_from_raw_parts(
                    NonNull::new((*root).ptr.cast::<T>()).unwrap(),
                    len,
                ),
                root,
            };
            debug!("ALLOCATED GC VALUE: {result:#?}");
            result
        }
    }

    #[must_use]
    pub fn new(value: T) -> Self {
        unsafe {
            let root = GC.alloc(value);
            let result = Self {
                inner: NonNull::new((*root).ptr.cast::<T>()).unwrap(),
                root,
            };

            debug!("ALLOCATED GC VALUE: {result:#?}");
            result
        }
    }
}

impl<T: ?Sized> GcRef<T> {
    pub fn mark(&mut self) {
        unsafe {
            debug!("== GC mark ==");
            debug!(self.root, (*self.root).ptr, (*self.root).seen);
            (*self.root).seen = true;
        }
    }

    pub fn is_marked(&self) -> bool {
        unsafe { (*self.root).seen }
    }
}

impl<T: ?Sized> AsMut<T> for GcRef<T> {
    fn as_mut(&mut self) -> &mut T {
        unsafe { self.inner.as_mut() }
    }
}

impl<T: ?Sized> AsRef<T> for GcRef<T> {
    fn as_ref(&self) -> &T {
        unsafe { self.inner.as_ref() }
    }
}

impl<T: ?Sized> Deref for GcRef<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { self.inner.as_ref() }
    }
}

use core::fmt;
use std::{
    alloc::{self, Layout},
    fmt::Debug,
    marker::PhantomData,
    ops::Deref,
    ptr::{self, null_mut},
};

use crate::debug;

pub static mut GC: Gc = Gc::new();

#[derive(Debug)]
struct Pool {
    next: *mut Pool,
    area: *mut u8,
    capacity: usize,
    used: usize,
}

impl Pool {
    pub const MIN_SIZE: usize = 1024 * 1024;
    pub const fn new() -> Self {
        Self {
            area: null_mut(),
            next: null_mut(),
            capacity: 0,
            used: 0,
        }
    }

    pub fn new_with_min_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(Self::MIN_SIZE);
        let area = unsafe { alloc::alloc(Layout::array::<u8>(capacity).unwrap()) };
        assert!(!area.is_null(), "Failed to allocate new pool.");

        Self {
            area,
            capacity,
            next: null_mut(),
            used: 0,
        }
    }

    unsafe fn allocate(&mut self, layout: Layout) -> Option<*mut u8> {
        if self.capacity == 0 {
            self.area = unsafe { alloc::alloc(Layout::array::<u8>(Self::MIN_SIZE).unwrap()) };
            assert!(!self.area.is_null(), "Failed to allocate new pool.");
            self.capacity = Self::MIN_SIZE;
            self.used = 0;
        }

        let current = unsafe { self.area.add(self.used) as usize };
        let aligned = (current + layout.align() - 1) & !(layout.align() - 1);
        let padding = aligned - current;

        if self.used.saturating_add(layout.size() + padding) > self.capacity {
            return None;
        }

        let start = self.used;
        self.used += layout.size() + padding;
        unsafe { Some(self.area.add(start + padding)) }
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    root: *mut GcHeader,
    class: usize,
}

#[derive(Debug)]
pub struct Gc {
    root: *mut GcHeader,
    buckets: [Bucket; 22],
    pool: *mut Pool,
    size: usize,
    threshold: usize,
}

impl Default for Gc {
    fn default() -> Self {
        Self::new()
    }
}

const MAX_CLASS: usize = 2usize.pow(15);

#[must_use]
pub fn size_class(layout: Layout) -> Option<(usize, usize)> {
    let total = layout.size() + layout.align();

    if total < 256 {
        let idx = total / 16;
        Some((idx, (idx + 1) * 16))
    } else if total < MAX_CLASS {
        let class = (total + 1).next_power_of_two().max(1024);
        let idx = class.trailing_zeros() as usize + 6;
        Some((idx, class))
    } else {
        None
    }
}

impl Gc {
    #[must_use]
    pub const fn new() -> Self {
        let mut buckets = [Bucket {
            root: null_mut(),
            class: 0,
        }; 22];

        let mut i = 0;
        while i < 22 {
            // mid-buckets
            if i >= 16 {
                buckets[i].class = 2usize.pow((i - 6) as u32);
            }
            // low buckets
            else {
                buckets[i].class = 16 + (i * 16);
            }
            i += 1;
        }

        Self {
            pool: null_mut(),
            root: null_mut(),
            buckets,
            size: 0,
            threshold: 2usize.pow(10),
        }
    }

    #[must_use]
    fn class_of(&self, layout: Layout) -> Option<usize> {
        for (idx, bucket) in self.buckets.iter().enumerate() {
            if layout.size() + layout.align() < bucket.class {
                return Some(idx);
            }
        }
        None
    }

    #[must_use]
    pub fn should_collect(&self) -> bool {
        self.size >= self.threshold
    }

    #[must_use]
    unsafe fn allocate(&mut self, layout: Layout) -> *mut u8 {
        if let Some((index, size)) = size_class(layout) {
            let root = self.buckets[index].root;

            if !root.is_null() {
                unsafe { self.buckets[index].root = (*self.buckets[index].root).next };
                debug!("FOUND REUSABLE ROOT: {root:?}");
                return root.cast::<u8>();
            }

            let layout = Layout::from_size_align(size, layout.align()).unwrap();

            if self.pool.is_null() {
                self.pool = Box::into_raw(Box::new(Pool::new()));
            }

            loop {
                if let Some(ptr) = unsafe { (*self.pool).allocate(layout) } {
                    break ptr;
                }

                let pool = Box::into_raw(Box::new(Pool::new_with_min_capacity(
                    layout.size() + layout.align(),
                )));
                unsafe { (*pool).next = self.pool };
                self.pool = pool;
            }
        } else {
            let pool = Box::into_raw(Box::new(Pool::new_with_min_capacity(
                layout.size() + layout.align(),
            )));
            unsafe { (*pool).next = self.pool };
            self.pool = pool;
            unsafe { (*pool).allocate(layout).unwrap() }
        }
    }

    #[must_use]
    fn allocate_vec<T>(&mut self, v: Vec<T>) -> *mut GcHeader {
        let length = v.len();

        let (layout, array_offset) = Layout::array::<T>(length)
            .and_then(|l| Layout::new::<GcHeader>().extend(l))
            .unwrap();

        let ptr = unsafe {
            if layout.size() != 0 {
                self.allocate(layout)
            } else {
                ptr::dangling_mut()
            }
        };

        if ptr.is_null() {
            alloc::handle_alloc_error(layout);
        }

        unsafe {
            ptr.cast::<GcHeader>().write(GcHeader {
                layout,
                length,
                next: null_mut(),
                seen: false,
                payload_offset: array_offset,
            });
            let array_ptr = unsafe { ptr.add(array_offset).cast::<T>() };
            for (i, value) in v.into_iter().enumerate() {
                array_ptr.add(i).write(value);
            }
        }

        self.size += layout.size();

        let root = ptr.cast::<GcHeader>();
        unsafe { (*root).next = self.root };
        self.root = root;
        root
    }

    #[must_use]
    fn alloc<T: Debug>(&mut self, value: T) -> *mut GcHeader {
        unsafe {
            let (layout, struct_offset) = Layout::new::<GcHeader>()
                .extend(Layout::new::<T>())
                .unwrap();

            let ptr = self.allocate(layout);

            if ptr.is_null() {
                alloc::handle_alloc_error(layout);
            }

            debug!(
                "GC TRY ALLOC: ptr={ptr:p}, size={}, type={},  value={:?}",
                layout.size(),
                std::any::type_name::<T>(),
                value,
            );

            ptr.cast::<GcHeader>().write(GcHeader {
                layout,
                next: null_mut(),
                seen: false,
                payload_offset: struct_offset,
                length: 0,
            });
            let value_ptr = ptr.add(struct_offset).cast::<T>();
            value_ptr.write(value);
            self.size += layout.size();

            debug!(
                "GC ALLOC: ptr={ptr:p}, type={}, self.size={}, self.threshold={}",
                std::any::type_name::<T>(),
                self.size,
                self.threshold
            );

            let root = ptr.cast::<GcHeader>();
            unsafe { (*root).next = self.root };
            self.root = root;
            root
        }
    }

    pub fn sweep(&mut self) {
        let mut prev: *mut GcHeader = null_mut();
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
                        root,
                        (*root).seen
                    );

                    if prev.is_null() {
                        self.root = next;
                    } else {
                        (*prev).next = next;
                    }

                    let layout = (*root).layout;

                    if layout.size() != 0
                        && let Some(bucket) = self.class_of(layout)
                    {
                        (*root).next = self.buckets[bucket].root;
                        self.buckets[bucket].root = root;
                    }

                    self.size -= layout.size();
                }

                root = next;
            }
        }
        self.threshold = (self.size * 2).max(1024 * 1024);
        debug!(self.threshold, self.size);
    }
}

#[derive(Debug)]
#[repr(C)]
pub struct GcHeader {
    pub layout: Layout,
    pub next: *mut GcHeader,
    pub seen: bool,
    pub payload_offset: usize,
    pub length: usize,
}

impl GcHeader {
    unsafe fn payload<T>(header: *mut Self) -> *mut T {
        unsafe {
            header
                .cast::<u8>()
                .add((*header).payload_offset)
                .cast::<T>()
        }
    }
}

pub struct GcRef<T: ?Sized> {
    root: *mut GcHeader,
    _marker: PhantomData<T>,
}

impl<T: Debug> GcRef<T> {
    #[must_use]
    pub fn from_vec(v: Vec<T>) -> GcRef<[T]> {
        unsafe {
            let root = GC.allocate_vec(v);
            let result = GcRef {
                root,
                _marker: PhantomData,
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
                root,
                _marker: PhantomData,
            };

            debug!("ALLOCATED GC VALUE: {result:#?}");
            result
        }
    }
}

impl<T: ?Sized + GcPointee> GcRef<T> {
    pub fn mark(&mut self) {
        unsafe {
            debug!("== GC mark ==");
            debug!(self.root, self.inner(), (*self.root).seen);
            (*self.root).seen = true;
        }
    }

    #[must_use]
    pub fn is_marked(&self) -> bool {
        unsafe { (*self.root).seen }
    }

    #[must_use]
    pub fn inner(&self) -> *mut T {
        unsafe { T::from_header(self.root) }
    }
}

impl<T: ?Sized + GcPointee> AsMut<T> for GcRef<T> {
    fn as_mut(&mut self) -> &mut T {
        unsafe { self.inner().as_mut_unchecked() }
    }
}

impl<T: ?Sized + GcPointee> AsRef<T> for GcRef<T> {
    fn as_ref(&self) -> &T {
        unsafe { self.inner().as_ref_unchecked() }
    }
}

impl<T: ?Sized + GcPointee> Deref for GcRef<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { self.inner().as_ref_unchecked() }
    }
}

impl<T: Sized + Debug> Debug for GcRef<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GcRef")
            .field("inner", &self.inner())
            .field("root", &self.root)
            .field("value", &**self)
            .finish()
    }
}

impl<T: Debug> Debug for GcRef<[T]> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GcRef")
            .field("inner", &self.inner())
            .field("root", &self.root)
            .field("value", &self.as_ref())
            .finish()
    }
}

impl<T: PartialEq + ?Sized + GcPointee> PartialEq for GcRef<T> {
    fn eq(&self, other: &Self) -> bool {
        unsafe { self.inner().as_ref() == other.inner().as_ref() }
    }
}

impl<T: ?Sized> Clone for GcRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized> Copy for GcRef<T> {}

pub trait GcPointee {
    unsafe fn from_header(header: *mut GcHeader) -> *mut Self;
}

impl<T: Sized> GcPointee for T {
    unsafe fn from_header(header: *mut GcHeader) -> *mut Self {
        unsafe { GcHeader::payload(header) }
    }
}

impl<T> GcPointee for [T] {
    unsafe fn from_header(header: *mut GcHeader) -> *mut Self {
        unsafe {
            let ptr = GcHeader::payload::<T>(header);
            std::ptr::slice_from_raw_parts_mut(ptr.cast::<T>(), (*header).length)
        }
    }
}

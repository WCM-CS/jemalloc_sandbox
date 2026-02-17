// Core state 
pub struct SandboxAllocator {
    pub arena_ptr: *mut u8,
    pub capacity: usize,

    // amount of bytes consumed by jemalloc, atomic for cas loop
    pub cursor: std::sync::atomic::AtomicUsize,
}

pub static mut GLOBAL_ARENA: Option<SandboxAllocator> = None;


// hooks
static mut SLAB_HOOKS: tikv_jemalloc_sys::extent_hooks_t = tikv_jemalloc_sys::extent_hooks_t {
    alloc: Some(jemalloc_allocation_hook),
    dalloc: None,
    destroy: None,
    commit: None,
    decommit: None,
    purge_lazy: None,
    purge_forced: None,
    split: None,
    merge: None,
};



// Jemalloc Allocation C Function Hook
// Called upon by jemalloc itself
unsafe extern "C" fn jemalloc_allocation_hook(
    _hooks: *mut tikv_jemalloc_sys::extent_hooks_t,
    _new_addr: *mut libc::c_void,
    size: usize,
    alignment: usize,
    zero: *mut bool,
    commit: *mut bool,
    _arena_ind: libc::c_uint,
) -> *mut libc::c_void {
    let slab = GLOBAL_ARENA.as_mut().expect("Slab not initialized!");

    // --- THREAD SAFE BUMP ALLOCATOR START ---
    let mut current = slab.cursor.load(std::sync::atomic::Ordering::Relaxed);
    let mut aligned_start;
    let mut next_cursor;

    // CAS LOOP (Compare and swap) ensure proper atomic operations
    // Standard operation for mutating atomics thread safe manner, can casue writer starvation but usually is the gold standard wehn we cannot convert to a waitless operation,
    loop {
        let align_mask = alignment - 1;
        aligned_start = (current + align_mask) & !align_mask;
        next_cursor = aligned_start + size;

        if next_cursor > slab.capacity {
            return std::ptr::null_mut(); // Slab is full
        }

        // Atomic Only return the pointer if we successfully 
        // updated the cursor before any other thread could.
        match slab.cursor.compare_exchange_weak(
            current,
            next_cursor,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::Relaxed,
        ) {
            Ok(_) => break, // Success
            Err(actual) => current = actual, // Brotehr ou lost the threads race, try again 
        }
    }
    // alloction completed
    // increment arena ptr to collect result aka the chunk requested by the thread
    let result_ptr = slab.arena_ptr.add(aligned_start) as *mut libc::c_void;

    // if *zero { // writing bytes is slow
    //     std::ptr::write_bytes(result_ptr, 0, size);
    // }
    
    *commit = true; 
    result_ptr
}


// carve up memory for the programs lifetime
pub unsafe fn program_memory_initialization(initialization_size_gb: usize) -> *mut u8 {
    let size = initialization_size_gb * 1024 * 1024 * 1024; // 8GB
    
    // libc handles this abstraction for us
    // Numbers preset from c library
    let ptr = libc::mmap(
        std::ptr::null_mut(),
        size,
        libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANON,
        -1,
        0,
    );

    if ptr == libc::MAP_FAILED {
        let error: String = format!("Failed to mmap {}GB slab! Check your system limits", initialization_size_gb);
        panic!("{error}");
    }

    // HOT TOUCHING, pushed pages to RAM
    for i in (0..size).step_by(4096) {
        std::ptr::write_volatile(ptr.add(i) as *mut u8, 0);
    }

    ptr as *mut u8
}

pub unsafe fn activate_sandbox(memory_size: usize) -> u32 {
    // Mmap the user requested memory
    let slab_ptr = program_memory_initialization(memory_size);
    
    // Initialize the Global State
    GLOBAL_ARENA = Some(SandboxAllocator {
        arena_ptr: slab_ptr,
        capacity: memory_size * 1024 * 1024 * 1024,
        cursor: std::sync::atomic::AtomicUsize::new(0),
    });

    //  Register hooks with a new arena via mallctl jemallco call
    let mut arena_index: u32 = 0; // jemalloc sets this for us, 0 is not the real id of the arena
    let mut unsigned_size = std::mem::size_of::<u32>();
    let hooks_ptr = std::ptr::addr_of!(SLAB_HOOKS) as *mut libc::c_void;

  

    // "arenas.create" takes a pointer to the hooks and returns the new Arena ID
    // this forces jemalloc to create an arena in C
    let res = tikv_jemalloc_sys::mallctl(
        // \0 requires trailing null char 
        b"arenas.create\0".as_ptr() as *const _,
        &mut arena_index as *mut _ as *mut libc::c_void,
        &mut unsigned_size,
        &hooks_ptr as *const _ as *mut libc::c_void,
        std::mem::size_of::<*mut tikv_jemalloc_sys::extent_hooks_t>(),
    );

    if res != 0 { panic!("Failed to create jemalloc arena!"); }


    
    let mut decay_ms: isize = -1; // -1 means "Never decay"
    //let mib = [0u8; 0]; // You can use format strings for mallctl paths

    // Turbo mode, make it aggresively eat the ram and rely on free list sooner rather than later

    // elimitate purge hook calls, OS reclamation attempts, cautious recycling is gone now,
    // instant reuse , drop gets warm free list reclamation/reuse
    //zero latency in drop/malloc fre its all actually free now
    //Set dirty decay (memory that has been written to)
    let dirty_decay_cmd = format!("arena.{}.dirty_decay_ms\0", arena_index);
    tikv_jemalloc_sys::mallctl(
        dirty_decay_cmd.as_ptr() as *const _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        &mut decay_ms as *mut _ as *mut libc::c_void,
        std::mem::size_of::<isize>(),
    );

    // Set muzzy decay (memory that the OS has been told is "less important")
    let muzzy_decay_cmd = format!("arena.{}.muzzy_decay_ms\0", arena_index);
    tikv_jemalloc_sys::mallctl(
        muzzy_decay_cmd.as_ptr() as *const _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        &mut decay_ms as *mut _ as *mut libc::c_void,
        std::mem::size_of::<isize>(),
    );


    arena_index
}


// required for heap allocation into arena
pub unsafe fn bind_thread_to_sandbox(arena_id: u32) {
    let unsigned_size = std::mem::size_of::<u32>();
    
    // This switches the "Default Arena" for the calling thread
    // Injection of heap lcoation into thread, thus si why it sirvives context switchin for fibers
    let res = tikv_jemalloc_sys::mallctl(
        b"thread.arena\0".as_ptr() as *const _,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        &arena_id as *const _ as *mut libc::c_void,
        unsigned_size,
    );

    if res != 0 {
        panic!("Failed to bind thread to the 8GB sandbox!");
    }
}




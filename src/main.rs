
use sallocator::bind_thread_to_sandbox;
use tikv_jemallocator::Jemalloc;


#[global_allocator]
static GLOBAL: Jemalloc = Jemalloc;

use tikv_jemalloc_ctl::{stats, epoch};

/*


// tokio application: (SATURATE THE THREADS)
let arena_id = unsafe { sallocator::activate_sandbox(8) };

let runtime = Builder::new_multi_thread()
    .enable_all()
    .on_thread_start(move || {
        unsafe { sallocator::bind_thread_to_sandbox(arena_id) };
    })
    .build()
    .unwrap();

    // then call block on the runtime 

*/

fn main() {
    println!("Hello, world!");

    // ON system boot global allocator is preset to Jemalloc
    // the systems mmaped arena is not sliced up yet

    // Carve up the memory as requested per the user
    let arena_id = unsafe { sallocator::activate_sandbox(8) };
    //this function allocated the memory for the programs lifetime,

    unsafe { bind_thread_to_sandbox(arena_id) };// pin this OS thread to the custom arena sandbox


   // let worker_handle = std::Thread

    

    println!("Thread bound to Arena ID: {}. Starting growth test...", arena_id);

    // 3. Create a HashMap. We start with a tiny capacity (16) 
    // so it has to grow many times.
    let mut test_map = std::collections::HashMap::with_capacity(16);

    // Track the cursor before we start
    let initial_usage = get_current_usage();
    println!("Initial Slab Usage: {} bytes", initial_usage);

    // 4. Fill the map with enough data to force multiple reallocations.
    // Each time it grows, jemalloc will request a new "extent" (chunk) 
    // from your 8GB slab via your CAS-loop hook.
    for i in 0..100_000 {
        test_map.insert(i, format!("Value for key: {}", i));
        
        if i % 25000 == 0 {
            println!("At {} items: Current Slab Usage = {} bytes", i, get_current_usage());
        }
    }

    let final_usage = get_current_usage();
    println!("--- Test Complete ---");
    println!("Final Slab Usage: {} bytes", final_usage);
    println!("Total growth from slab: {} bytes\n", final_usage - initial_usage);


    test_map.clear();
    for i in 0..100_000 {
        test_map.insert(i, format!("Value for key: {}", i));
        
        if i % 25000 == 0 {
            println!("At {} items: Current Slab Usage = {} bytes", i, get_current_usage());
        }
    }

    let final_usage = get_current_usage();
    println!("--- Test Complete ---");
    println!("Final Slab Usage: {} bytes", final_usage);
    println!("Total growth from slab: {} bytes\n", final_usage - initial_usage);







    #[cfg(not(target_env = "msvc"))]
    {
        
        epoch::advance().unwrap();
        
        let allocated = stats::allocated::read().unwrap();
        let resident = stats::resident::read().unwrap();
        println!("Jemalloc Stats -> Allocated: {} bytes, Resident: {} bytes", allocated, resident);
    }

}

fn get_current_usage() -> usize {
    unsafe {
        if let Some(ref slab) = sallocator::GLOBAL_ARENA {
            slab.cursor.load(std::sync::atomic::Ordering::SeqCst)
        } else {
            0
        }
    }
}


// #[test]
// fn test_sandbox_allocation() {
    
//     let gb_size: usize = 8;
//     unsafe {
//         let arena_id = sallocator::activate_sandbox(gb_size);
//         let slab_start = sallocator::GLOBAL_ARENA.as_ref().unwrap().arena_ptr as usize;
//         let slab_end = slab_start + (gb_size * 1024 * 1024 * 1024);

//         let mut unsigned_size = std::mem::size_of::<u32>();
//         tikv_jemalloc_sys::mallctl(
//             b"thread.arena\0".as_ptr() as *const _,
//             std::ptr::null_mut(),
//             std::ptr::null_mut(),
//             &arena_id as *const _ as *mut libc::c_void,
//             unsigned_size,
//         );
//         let my_data = Box::new([0u8; 1024]);
//         let data_addr = (&*my_data as *const _) as usize;

//         println!("Slab Range: 0x{:x} - 0x{:x}", slab_start, slab_end);
//         println!("Object Addr: 0x{:x}", data_addr);

//         assert!(data_addr >= slab_start && data_addr < slab_end, 
//                 "Memory was NOT allocated from the sandbox!");
//     }
// }
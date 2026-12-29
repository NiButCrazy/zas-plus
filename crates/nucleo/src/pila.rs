//! La protección de pila de los decodificadores en C (`.cargo/config.toml`), con clave propia.
//!
//! La de MinGW sortea su clave antes de `main`, y para eso Windows carga `cryptbase.dll`, que busca
//! primero en la carpeta del programa. Acá la clave sale del mismo sorteo que usa Rust.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::atomic::{AtomicUsize, Ordering};

/// La lee cada función protegida, al entrar y al salir.
#[unsafe(no_mangle)]
static __stack_chk_guard: AtomicUsize = AtomicUsize::new(0x9E37_79B9_7F4A_7C00);

/// Un archivo malicioso pisó la pila: ya no se puede confiar en nada, ni siquiera para avisar.
#[unsafe(no_mangle)]
extern "C" fn __stack_chk_fail() -> ! {
    std::process::abort()
}

/// Va al principio de `main`, antes de que se use ningún decodificador.
pub fn proteger_la_pila() {
    // El byte bajo queda en cero, así copiar un texto de más no alcanza para repetir la clave.
    let clave = RandomState::new().build_hasher().finish() as usize & !0xFF;
    __stack_chk_guard.store(clave, Ordering::SeqCst);
    // Sin esta mención, el enlazador podría traer la versión de MinGW.
    std::hint::black_box(__stack_chk_fail as extern "C" fn() -> !);
}

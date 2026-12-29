# Fuerza el CRT dinámico en las bibliotecas C que compila turbojpeg-sys con MSVC.
# Rust y libwebp-sys ya usan /MD (/MDd en depuración); sin esto, libjpeg-turbo usa
# el CRT estático (/MTd) y el enlazador avisa LNK4098 por mezclar LIBCMTD y LIBCMT.
set(WITH_CRT_DLL ON CACHE BOOL "" FORCE)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>DLL" CACHE STRING "" FORCE)
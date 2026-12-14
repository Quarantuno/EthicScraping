"""Optional loader for the Rust SimHash accumulator."""
import ctypes
import os
from functools import lru_cache
from pathlib import Path


@lru_cache(maxsize=1)
def load_accumulator():
    path = os.environ.get("SCRAPELLM_SIMHASH_LIB")
    if not path:
        return None

    function = ctypes.CDLL(str(Path(path).resolve())).simhash64
    function.argtypes = [ctypes.POINTER(ctypes.c_uint64), ctypes.c_size_t]
    function.restype = ctypes.c_uint64
    return function


@lru_cache(maxsize=1)
def load_token_hasher():
    """Earlier native builds only export simhash64."""
    path = os.environ.get("SCRAPELLM_SIMHASH_LIB")
    if not path:
        return None
    library = ctypes.CDLL(str(Path(path).resolve()))
    function = getattr(library, "simhash64_tokens", None)
    if function is not None:
        function.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_size_t]
        function.restype = ctypes.c_uint64
    return function

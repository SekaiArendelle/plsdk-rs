"""Thin ctypes bindings for the PLSDK C ABI.

The native library owns no Python objects. Experiment handles and returned
subject strings are released through their matching C functions; do not use an
Experiment from multiple threads at once.
"""

from __future__ import annotations

import ctypes
import json
import os
import sys
from pathlib import Path
from typing import Any


class PlsdkError(RuntimeError):
    """An error reported by the native PLSDK C ABI."""

    def __init__(self, message: str, status: int | None = None) -> None:
        super().__init__(message)
        self.status = status


def _library_path() -> Path:
    configured = os.environ.get("PLSDK_LIB")
    if configured is not None:
        if not configured:
            raise OSError("PLSDK_LIB is set to an empty path; set it to the PLSDK shared library")
        return Path(configured).expanduser().resolve()

    repository_root = Path(__file__).resolve().parents[2]
    if sys.platform == "win32":
        library_name = "plsdk.dll"
    elif sys.platform == "darwin":
        library_name = "libplsdk.dylib"
    else:
        library_name = "libplsdk.so"
    return repository_root / "target" / "release" / library_name


def _read_last_error() -> str:
    message = _LIB.plsdk_last_error()
    return message.decode("utf-8", errors="replace") if message else ""


def _check_status(status: int) -> None:
    if status != 0:
        raise PlsdkError(_read_last_error() or "PLSDK C API call failed without an error message", status)


def _encode_text(value: str, what: str) -> bytes:
    if not isinstance(value, str):
        raise TypeError(f"{what} must be a string")
    if "\0" in value:
        raise ValueError(f"{what} must not contain NUL characters")
    return value.encode("utf-8")


def _encode_path(path: os.PathLike[str] | str) -> bytes:
    value = os.fspath(path)
    if isinstance(value, bytes):
        value = value.decode("utf-8")
    return _encode_text(value, "path")


def _configure_library(library: ctypes.CDLL) -> None:
    """Declare every exported C function and its ABI-sized types."""
    library.plsdk_abi_version.argtypes = []
    library.plsdk_abi_version.restype = ctypes.c_uint32

    library.plsdk_experiment_new.argtypes = []
    library.plsdk_experiment_new.restype = ctypes.c_void_p

    library.plsdk_experiment_free.argtypes = [ctypes.c_void_p]
    library.plsdk_experiment_free.restype = None

    library.plsdk_experiment_element_count.argtypes = [ctypes.c_void_p]
    library.plsdk_experiment_element_count.restype = ctypes.c_size_t

    library.plsdk_experiment_wire_count.argtypes = [ctypes.c_void_p]
    library.plsdk_experiment_wire_count.restype = ctypes.c_size_t

    library.plsdk_experiment_add_element_json.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
    library.plsdk_experiment_add_element_json.restype = ctypes.c_int32

    library.plsdk_experiment_add_wire.argtypes = [
        ctypes.c_void_p,
        ctypes.c_char_p,
        ctypes.c_uint8,
        ctypes.c_char_p,
        ctypes.c_uint8,
        ctypes.c_int32,
    ]
    library.plsdk_experiment_add_wire.restype = ctypes.c_int32

    library.plsdk_experiment_remove_element.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
    library.plsdk_experiment_remove_element.restype = ctypes.c_int32

    library.plsdk_experiment_save.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
    library.plsdk_experiment_save.restype = ctypes.c_int32

    library.plsdk_experiment_load.argtypes = [ctypes.c_char_p]
    library.plsdk_experiment_load.restype = ctypes.c_void_p

    # The getter returns an allocated pointer that must be passed unchanged to
    # plsdk_string_free; c_char_p would hide that pointer and make freeing unsafe.
    library.plsdk_experiment_subject.argtypes = [ctypes.c_void_p]
    library.plsdk_experiment_subject.restype = ctypes.c_void_p

    library.plsdk_string_free.argtypes = [ctypes.c_void_p]
    library.plsdk_string_free.restype = None

    library.plsdk_last_error.argtypes = []
    library.plsdk_last_error.restype = ctypes.c_char_p


_LIBRARY_PATH = _library_path()
try:
    _LIB = ctypes.CDLL(str(_LIBRARY_PATH))
except OSError as exc:
    raise OSError(
        f"Could not load PLSDK shared library at {_LIBRARY_PATH}. "
        "Build it from the repository root with `cargo build --release`. "
        f"Loader error: {exc}"
    ) from exc
_configure_library(_LIB)

_abi_version = _LIB.plsdk_abi_version()
if _abi_version != 1:
    raise RuntimeError(
        f"Unsupported PLSDK C ABI version {_abi_version} in {_LIBRARY_PATH}; expected version 1"
    )


_COLOR_CODES = {"black": 0, "blue": 1, "red": 2, "green": 3, "yellow": 4}


class Experiment:
    """An owned native experiment handle.

    Handles are not thread-safe. Calls on a single Experiment must be serialized
    by the caller. ``subject`` is read-only because the current C ABI exposes a
    getter but no setter.
    """

    def __init__(self) -> None:
        handle = _LIB.plsdk_experiment_new()
        if not handle:
            raise PlsdkError(_read_last_error() or "PLSDK returned a null experiment handle")
        self._handle: int | None = handle

    @classmethod
    def _from_handle(cls, handle: int) -> Experiment:
        instance = cls.__new__(cls)
        instance._handle = handle
        return instance

    def _require_handle(self) -> int:
        handle = getattr(self, "_handle", None)
        if handle is None:
            raise RuntimeError("Experiment is closed")
        return handle

    def close(self) -> None:
        """Release the native handle; repeated calls are harmless.

        Safe to call from ``__del__`` during interpreter shutdown: the native free
        function is resolved before the handle is cleared, and a library that has already
        been torn down is handled without raising.
        """
        handle = getattr(self, "_handle", None)
        if handle is None:
            return
        free = getattr(globals().get("_LIB"), "plsdk_experiment_free", None)
        if free is None:
            # Interpreter shutdown already dropped the library; the process is exiting,
            # so the OS reclaims the allocation.
            self._handle = None
            return
        self._handle = None
        free(handle)

    def __enter__(self) -> Experiment:
        self._require_handle()
        return self

    def __exit__(self, exc_type: Any, exc: Any, traceback: Any) -> None:
        self.close()

    def __del__(self) -> None:
        try:
            self.close()
        except BaseException:
            # Finalizers must not leak exceptions during interpreter shutdown.
            pass

    def add_element(self, element: Any) -> None:
        """Add a dictionary or an object providing ``to_json()``."""
        value = element if isinstance(element, dict) else getattr(element, "to_json", None)
        if not isinstance(element, dict):
            if not callable(value):
                raise TypeError("element must be a dict or provide to_json()")
            value = value()
        if isinstance(value, dict):
            json_bytes = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        elif isinstance(value, str):
            json_bytes = _encode_text(value, "element JSON")
        else:
            raise TypeError("element.to_json() must return a dict or JSON string")
        _check_status(_LIB.plsdk_experiment_add_element_json(self._require_handle(), json_bytes))

    def add_wire(
        self,
        source_id: str,
        source_pin: int,
        target_id: str,
        target_pin: int,
        color: str = "blue",
    ) -> None:
        """Connect two numeric pins using one of the five named wire colours."""
        try:
            color_code = _COLOR_CODES[color.lower()]
        except (AttributeError, KeyError) as exc:
            raise ValueError(f"color must be one of {', '.join(_COLOR_CODES)}") from exc
        source_pin_value = int(source_pin)
        target_pin_value = int(target_pin)
        if not 0 <= source_pin_value <= 255 or not 0 <= target_pin_value <= 255:
            raise ValueError("pin labels must be integers in the range 0..255")
        _check_status(
            _LIB.plsdk_experiment_add_wire(
                self._require_handle(),
                _encode_text(source_id, "source_id"),
                source_pin_value,
                _encode_text(target_id, "target_id"),
                target_pin_value,
                color_code,
            )
        )

    def remove_element(self, identifier: str) -> None:
        _check_status(
            _LIB.plsdk_experiment_remove_element(
                self._require_handle(), _encode_text(identifier, "identifier")
            )
        )

    @property
    def element_count(self) -> int:
        return int(_LIB.plsdk_experiment_element_count(self._require_handle()))

    @property
    def wire_count(self) -> int:
        return int(_LIB.plsdk_experiment_wire_count(self._require_handle()))

    @property
    def subject(self) -> str | None:
        """Experiment subject, or ``None`` when absent; currently read-only."""
        pointer = _LIB.plsdk_experiment_subject(self._require_handle())
        if not pointer:
            message = _read_last_error()
            if message:
                raise PlsdkError(message)
            return None
        try:
            return ctypes.string_at(pointer).decode("utf-8", errors="replace")
        finally:
            _LIB.plsdk_string_free(pointer)

    def save(self, path: os.PathLike[str] | str) -> None:
        _check_status(
            _LIB.plsdk_experiment_save(self._require_handle(), _encode_path(path))
        )

    @classmethod
    def load(cls, path: os.PathLike[str] | str) -> Experiment:
        handle = _LIB.plsdk_experiment_load(_encode_path(path))
        if not handle:
            raise PlsdkError(_read_last_error() or "PLSDK returned a null experiment handle")
        try:
            return cls._from_handle(handle)
        except BaseException:
            # Adopting the handle failed (allocation error, subclass override, ...):
            # release it rather than leaking a native experiment.
            _LIB.plsdk_experiment_free(handle)
            raise


__all__ = ["Experiment", "PlsdkError"]

use pyo3::exceptions::{PyTypeError, PyUnicodeDecodeError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyList, PyString, PyTuple};

mod keywords;
mod lexer;
mod simd;
mod splitter;

/// Decode `str | bytes | bytearray` into a `String` following `sqlparse`'s exact encoding contract.
fn decode_sql_input(obj: &Bound<'_, PyAny>, encoding: Option<&str>) -> PyResult<String> {
    if let Ok(s) = obj.cast::<PyString>() {
        return Ok(s.to_cow()?.into_owned());
    }

    let raw_bytes: Vec<u8> = if let Ok(b) = obj.cast::<PyBytes>() {
        b.as_bytes().to_vec()
    } else if let Ok(ba) = obj.cast::<PyByteArray>() {
        // SAFETY: we copy immediately without calling back into Python.
        unsafe { ba.as_bytes().to_vec() }
    } else {
        let type_repr = obj.get_type().repr()?.to_cow()?.into_owned();
        return Err(PyTypeError::new_err(format!(
            "Expected text or file-like object, got {type_repr}"
        )));
    };

    if let Some(enc) = encoding {
        if enc.eq_ignore_ascii_case("utf-8") || enc.eq_ignore_ascii_case("utf8") {
            match std::str::from_utf8(&raw_bytes) {
                Ok(s) => return Ok(s.to_owned()),
                Err(e) => {
                    return Err(PyErr::from_value(
                        PyUnicodeDecodeError::new_utf8(obj.py(), &raw_bytes, e)?.into_any(),
                    ));
                }
            }
        }
        let py = obj.py();
        let py_bytes = PyBytes::new(py, &raw_bytes);
        let decoded = py_bytes.call_method1("decode", (enc,))?;
        return Ok(decoded.cast::<PyString>()?.to_cow()?.into_owned());
    }

    match std::str::from_utf8(&raw_bytes) {
        Ok(s) => Ok(s.to_owned()),
        Err(_) => {
            let py = obj.py();
            let py_bytes = PyBytes::new(py, &raw_bytes);
            let decoded = py_bytes.call_method1("decode", ("unicode-escape",))?;
            Ok(decoded.cast::<PyString>()?.to_cow()?.into_owned())
        }
    }
}

/// Tokenize SQL into a list of `(token_kind_id: int, value: str)` tuples.
#[pyfunction]
#[pyo3(signature = (sql, encoding=None))]
fn tokenize_raw<'py>(
    py: Python<'py>,
    sql: &Bound<'py, PyAny>,
    encoding: Option<&str>,
) -> PyResult<Bound<'py, PyList>> {
    let text = decode_sql_input(sql, encoding)?;
    let tokens = lexer::tokenize_str(&text);
    let out = PyList::empty(py);
    for tok in tokens {
        let pair = PyTuple::new(
            py,
            [
                (tok.kind as u8).into_pyobject(py)?.into_any(),
                PyString::new(py, tok.value).into_any(),
            ],
        )?;
        out.append(pair)?;
    }
    Ok(out)
}

/// Split SQL directly into a list of statement strings.
#[pyfunction]
#[pyo3(signature = (sql, encoding=None, strip_semicolon=false))]
fn split_fast<'py>(
    py: Python<'py>,
    sql: &Bound<'py, PyAny>,
    encoding: Option<&str>,
    strip_semicolon: bool,
) -> PyResult<Bound<'py, PyList>> {
    let text = decode_sql_input(sql, encoding)?;
    let stmts = splitter::split_sql(&text, strip_semicolon);
    let out = PyList::empty(py);
    for s in stmts {
        out.append(PyString::new(py, &s))?;
    }
    Ok(out)
}

#[pymodule(gil_used = false)]
fn _psqlparse(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(tokenize_raw, m)?)?;
    m.add_function(wrap_pyfunction!(split_fast, m)?)?;
    Ok(())
}

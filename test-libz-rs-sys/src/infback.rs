use core::ffi::{c_int, c_uchar, c_uint, c_void};
use core::mem::MaybeUninit;
use libz_sys as libz_ng_sys;

use crate::assert_eq_rs_ng;

#[test]
fn edge_cases() {
    let mut tiny_window = [0u8; 16];

    assert_eq!(
        assert_eq_rs_ng! {
            {
                let mut stream = MaybeUninit::uninit();
                inflateBackInit_(
                    stream.as_mut_ptr(),
                    20,
                    tiny_window.as_mut_ptr(),
                    zlibVersion(),
                    core::mem::size_of::<z_stream>() as _ ,
                )
            }
        },
        libz_ng_sys::Z_STREAM_ERROR
    );

    assert_eq!(
        assert_eq_rs_ng! {
            {
                let mut stream = MaybeUninit::uninit();
                inflateBackInit_(
                    stream.as_mut_ptr(),
                    15,
                    core::ptr::null_mut(),
                    zlibVersion(),
                    core::mem::size_of::<z_stream>() as _ ,
                )
            }
        },
        libz_ng_sys::Z_STREAM_ERROR
    );
}

fn run_inflate_back_with_window<const CHUNK: usize>(
    input: &[u8],
    poison: u8,
) -> (c_int, Vec<u8>) {
    let mut strm = MaybeUninit::zeroed();
    let mut window = vec![poison; 1 << 15];

    let mut in_ctx = InputCtx {
        data: input,
        pos: 0,
    };
    let mut out_ctx = OutputCtx { buf: Vec::new() };

    let in_desc: *mut c_void = &mut in_ctx as *mut _ as *mut c_void;
    let out_desc: *mut c_void = &mut out_ctx as *mut _ as *mut c_void;

    unsafe {
        let ret = libz_rs_sys::inflateBackInit_(
            strm.as_mut_ptr(),
            15,
            window.as_mut_ptr(),
            libz_rs_sys::zlibVersion(),
            core::mem::size_of::<libz_rs_sys::z_stream>() as c_int,
        );
        assert_eq!(ret, libz_rs_sys::Z_OK);

        let ret = libz_rs_sys::inflateBack(
            strm.as_mut_ptr(),
            Some(pull_cb::<CHUNK>),
            in_desc,
            Some(push_cb),
            out_desc,
        );

        let _ = libz_rs_sys::inflateBackEnd(strm.as_mut_ptr());
        (ret, out_ctx.buf)
    }
}

#[test]
fn invalid_distance_before_output_is_data_error() {
    // Corrupt raw stream whose first match reaches back before any output
    // exists. The window is caller-owned and may contain uninitialized or
    // stale bytes, so inflateBack must reject it without reading them.
    const INPUT: [u8; 31] = [
        0x63, 0x79, 0x13, 0x23, 0xf1, 0x3c, 0xb2, 0xb9, 0xec, 0xed, 0x8a, 0x33, 0x81, 0x38, 0x60,
        0x28, 0x9c, 0x15, 0xc5, 0xd4, 0xdb, 0x50, 0x9c, 0x11, 0xf9, 0xf0, 0xc7, 0x20, 0x6a, 0x94,
        0x49,
    ];

    let (ret_a, out_a) = run_inflate_back_with_window::<28>(&INPUT, 0xaa);
    let (ret_b, out_b) = run_inflate_back_with_window::<28>(&INPUT, 0x55);

    assert_eq!(ret_a, libz_rs_sys::Z_DATA_ERROR);
    assert_eq!(ret_b, libz_rs_sys::Z_DATA_ERROR);
    assert_eq!(out_a, out_b);
}

struct ChunkedInputCtx<'a> {
    data: &'a [u8],
    pos: usize,
    chunk: usize,
}

unsafe extern "C" fn pull_chunked_cb(
    desc: *mut c_void,
    buf: *mut *const c_uchar,
) -> c_uint {
    let Some(ctx) = desc.cast::<ChunkedInputCtx>().as_mut() else {
        return 0;
    };
    if ctx.pos >= ctx.data.len() {
        *buf = core::ptr::null();
        return 0;
    }
    let remaining = ctx.data.len() - ctx.pos;
    let chunk = Ord::min(ctx.chunk, remaining);
    *buf = ctx.data[ctx.pos..].as_ptr();
    ctx.pos += chunk;
    chunk as c_uint
}

fn run_inflate_back_chunked(input: &[u8], chunk: usize, poison: u8) -> (c_int, Vec<u8>) {
    let mut strm = MaybeUninit::zeroed();
    let mut window = vec![poison; 1 << 15];
    let mut in_ctx = ChunkedInputCtx {
        data: input,
        pos: 0,
        chunk,
    };
    let mut out_ctx = OutputCtx { buf: Vec::new() };

    let in_desc: *mut c_void = &mut in_ctx as *mut _ as *mut c_void;
    let out_desc: *mut c_void = &mut out_ctx as *mut _ as *mut c_void;

    unsafe {
        let ret = libz_rs_sys::inflateBackInit_(
            strm.as_mut_ptr(),
            15,
            window.as_mut_ptr(),
            libz_rs_sys::zlibVersion(),
            core::mem::size_of::<libz_rs_sys::z_stream>() as c_int,
        );
        assert_eq!(ret, libz_rs_sys::Z_OK);

        let ret = libz_rs_sys::inflateBack(
            strm.as_mut_ptr(),
            Some(pull_chunked_cb),
            in_desc,
            Some(push_cb),
            out_desc,
        );
        let _ = libz_rs_sys::inflateBackEnd(strm.as_mut_ptr());
        (ret, out_ctx.buf)
    }
}

#[test]
fn fast_path_invalid_distance_does_not_read_stale_window() {
    // Fixed-Huffman block with 20 literals followed by a length-3 match at
    // distance 32, which reaches before the start of output. Trailing ignored
    // bytes keep enough input available for the inflate_fast path.
    const INPUT: [u8; 44] = [
        0x73, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74, 0x74,
        0x74, 0x74, 0x74, 0x74, 0x74, 0x04, 0xca, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    for chunk in 1..=INPUT.len() {
        let (ret_a, out_a) = run_inflate_back_chunked(&INPUT, chunk, 0xaa);
        let (ret_b, out_b) = run_inflate_back_chunked(&INPUT, chunk, 0x55);

        assert_eq!(
            ret_a,
            libz_rs_sys::Z_DATA_ERROR,
            "chunk size {chunk}: got {ret_a}"
        );
        assert_eq!(ret_b, libz_rs_sys::Z_DATA_ERROR, "chunk size {chunk}");
        assert_eq!(out_a, out_b, "chunk size {chunk}: window-dependent output");
    }
}

#[test]
fn blow_up_the_stack_1() {
    const INPUT: &[u8] = include_bytes!("test-data/blow_up_the_stack_1.gz");
    entry(INPUT);
}

#[test]
fn blow_up_the_stack_2() {
    const INPUT: &[u8] = include_bytes!("test-data/blow_up_the_stack_2.gz");
    entry(INPUT);
}

#[test]
fn various() {
    let inputs = &[
        include_bytes!("test-data/compression-corpus/The fastest WASM zlib.md.gzip-0.gz")
            .as_slice(),
        include_bytes!("test-data/compression-corpus/The fastest WASM zlib.md.gzip-9.gz")
            .as_slice(),
        include_bytes!("test-data/compression-corpus/The fastest WASM zlib.md.gzip-filtered-9.gz")
            .as_slice(),
        include_bytes!("test-data/compression-corpus/The fastest WASM zlib.md.gzip-fixed-9.gz")
            .as_slice(),
        include_bytes!("test-data/compression-corpus/The fastest WASM zlib.md.gzip-huffman-9.gz")
            .as_slice(),
        include_bytes!("test-data/compression-corpus/The fastest WASM zlib.md.gzip-rle-9.gz")
            .as_slice(),
    ];

    for input in inputs {
        entry(input);
    }
}

fn entry(input: &[u8]) {
    differential_inflate_back::<1>(input);
    differential_inflate_back::<15>(input);
    differential_inflate_back::<512>(input);
}

fn differential_inflate_back<const CHUNK: usize>(input: &[u8]) {
    // Per the documentation, only window_bits 15 is supported.
    let window_bits = 15;

    let rs_out = run_inflate_back_rs::<CHUNK>(input, window_bits);

    if cfg!(miri) {
        return;
    }

    let ng_out = run_inflate_back_ng::<CHUNK>(input, window_bits);

    if let (Ok(ng_out), Ok(rs_out)) = (&ng_out, &rs_out) {
        assert_eq!(ng_out.len(), rs_out.len());

        for (i, (a, b)) in ng_out.iter().zip(rs_out).enumerate() {
            if a != b {
                println!("{:?}", &ng_out[i..]);
                println!("{:?}", &rs_out[i..]);
            }

            assert_eq!(a, b, "failed at position {} of {}", i, ng_out.len());
        }
    }

    assert_eq!(
        ng_out, rs_out,
        "inflateBack mismatch for window_bits = {window_bits}, CHUNK = {CHUNK}",
    );
}

/// Shared input context for the inflateBack `in` callback.
struct InputCtx<'a> {
    data: &'a [u8],
    pos: usize,
}

/// Shared output context for the inflateBack `out` callback.
struct OutputCtx {
    buf: Vec<u8>,
}

/// `in` callback: supplies more compressed data to inflateBack.
unsafe extern "C" fn pull_cb<const CHUNK: usize>(
    desc: *mut c_void,
    buf: *mut *const c_uchar,
) -> c_uint {
    let Some(ctx) = desc.cast::<InputCtx>().as_mut() else {
        return 0;
    };

    if ctx.pos >= ctx.data.len() {
        // No more data
        *buf = core::ptr::null();
        return 0;
    }

    // Feed one byte at a time (stress the state machine a bit)
    let remaining = ctx.data.len() - ctx.pos;
    let chunk = Ord::min(CHUNK, remaining);

    let ptr = ctx.data[ctx.pos..].as_ptr();
    *buf = ptr;

    ctx.pos += chunk;
    chunk as c_uint
}

/// `out` callback: collects decompressed bytes from inflateBack.
///
/// C signature:
///   int out_func(void *desc, unsigned char *buf, unsigned len);
unsafe extern "C" fn push_cb(desc: *mut c_void, buf: *mut c_uchar, len: c_uint) -> c_int {
    let Some(ctx) = desc.cast::<OutputCtx>().as_mut() else {
        // Signal error; inflateBack will return Z_BUF_ERROR.
        return 1;
    };

    let slice = core::slice::from_raw_parts(buf as *const u8, len as usize);
    ctx.buf.extend_from_slice(slice);

    // 0 means "ok, continue"
    0
}

fn run_inflate_back_ng<const CHUNK: usize>(
    input: &[u8],
    window_bits: c_int,
) -> Result<Vec<u8>, c_int> {
    let mut strm = MaybeUninit::zeroed();
    let mut window = vec![0xAA; 1 << window_bits];

    let mut in_ctx = InputCtx {
        data: input,
        pos: 0,
    };
    let mut out_ctx = OutputCtx { buf: Vec::new() };

    let in_desc: *mut c_void = &mut in_ctx as *mut _ as *mut c_void;
    let out_desc: *mut c_void = &mut out_ctx as *mut _ as *mut c_void;

    unsafe {
        let ret = libz_ng_sys::inflateBackInit_(
            strm.as_mut_ptr(),
            window_bits,
            window.as_mut_ptr(),
            libz_ng_sys::zlibVersion(),
            core::mem::size_of::<libz_ng_sys::z_stream>() as c_int,
        );

        if ret != libz_ng_sys::Z_OK {
            return Err(ret);
        }

        let ret = libz_ng_sys::inflateBack(
            strm.as_mut_ptr(),
            pull_cb::<CHUNK>,
            in_desc,
            push_cb,
            out_desc,
        );

        let _ = libz_ng_sys::inflateBackEnd(strm.as_mut_ptr());

        match ret {
            libz_ng_sys::Z_STREAM_END => Ok(out_ctx.buf),
            _ => Err(ret),
        }
    }
}

fn run_inflate_back_rs<const CHUNK: usize>(
    input: &[u8],
    window_bits: c_int,
) -> Result<Vec<u8>, c_int> {
    let mut strm = MaybeUninit::zeroed();
    let mut window = vec![0xAA; 1 << window_bits];

    let mut in_ctx = InputCtx {
        data: input,
        pos: 0,
    };
    let mut out_ctx = OutputCtx { buf: Vec::new() };

    let in_desc: *mut c_void = &mut in_ctx as *mut _ as *mut c_void;
    let out_desc: *mut c_void = &mut out_ctx as *mut _ as *mut c_void;

    unsafe {
        let ret = libz_rs_sys::inflateBackInit_(
            strm.as_mut_ptr(),
            window_bits,
            window.as_mut_ptr(),
            libz_rs_sys::zlibVersion(),
            core::mem::size_of::<libz_rs_sys::z_stream>() as c_int,
        );

        if ret != libz_rs_sys::Z_OK {
            return Err(ret);
        }

        let ret = libz_rs_sys::inflateBack(
            strm.as_mut_ptr(),
            Some(pull_cb::<CHUNK>),
            in_desc,
            Some(push_cb),
            out_desc,
        );

        let _ = libz_rs_sys::inflateBackEnd(strm.as_mut_ptr());

        match ret {
            libz_rs_sys::Z_STREAM_END => Ok(out_ctx.buf),
            _ => Err(ret),
        }
    }
}

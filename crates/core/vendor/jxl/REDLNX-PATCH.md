# Local decoding correction

Source: jxl 0.8.0 from crates.io, upstream revision
`9a08ca643fd2d01f803dd0be6a5bebc9cc11e597` (subdirectory `jxl`,
https://github.com/libjxl/jxl-rs). Copyright and licensing files are
preserved from the published crate.

Only `src/frame/mod.rs` changes: `DecoderState::modular_storage` no longer
trusts the header flag `modular_16bit_sufficient` and always decodes modular
data in 32-bit buffers, as libjxl does.

The JPEG XL tiles of the enhanced image in Adobe DNG files (DNG 1.7,
16-bit linear RGB, VarDCT) set the flag while their modular streams exceed
i16. With 16-bit buffers the decoder wraps clipped highlights to negative
values. With 32-bit buffers the decoded tiles match libjxl within one code
value out of 65535.

Remove this patch when a published release decodes these tiles without it.

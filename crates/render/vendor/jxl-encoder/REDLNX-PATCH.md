# Local memory correction

Source: jxl-encoder 0.3.4 from crates.io, upstream revision
`a8a51052a22d469d668e9ed0fd4668305f431c16` (subdirectory `jxl-encoder`).
Copyright and licensing files are preserved from the published crate.

Only `src/vardct/ac_strategy.rs` changes encoder behavior: each parallel
AC-strategy result retains its own rectangle instead of a full-image map.
The temporary full-image map used while computing a tile is unchanged;
at most the active workers hold these maps. Transform selection, arithmetic,
quantization, order and the merged strategy bytes are unchanged.

`src/api.rs` tables the u16 gamma linearization: the same `fast_powf` is
evaluated once per code instead of once per sample, with identical output.

`src/vardct/xyb.rs` honours non-D65 white points in `primaries_to_srgb_matrix`
via Bradford adaptation to D65; D65 encodings are unchanged.

At 7728 x 5152, the old collector retained 9,801 maps of 622,104 bytes,
about 5.68 GiB solely for disjoint tile results. The compact results together
hold 622,104 bytes. This is independent of the ONNX model and provider.

Remove this patch when a published release fixes this allocation and passes
RedLnx codec byte-identity and native-plane lifecycle checks. An upgrade that
changes codec mathematics requires the existing fidelity checks as well.

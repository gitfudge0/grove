# Vendored `sum_tree`

This directory is a local copy of Zed's `crates/sum_tree` at commit
`7961eb5d2d5b0ad69295872b97cd293e66fd59b3` from
<https://github.com/zed-industries/zed>. The crate's manifest declares the
Apache-2.0 license; the upstream license text and copyright notice are in
[`LICENSE-APACHE`](LICENSE-APACHE). Grove redirects the pinned Zed git source
to this path with Cargo's `[patch]` mechanism.

At this revision upstream removed the `ztracing` instrumentation dependency.
Grove retains this local copy for its focus-tree optimization. Workspace-inherited
manifest values are expanded so this crate builds outside the Zed workspace.

- Added a strictly increasing-key append path to `insert_or_replace`. GPUI
  rebuilds ordered focus entries every frame; this avoids repeatedly copying
  the tree prefix. Equal and out-of-order keys retain the original replacement
  algorithm. Mixed insert/remove operations and shared snapshots are checked
  against `BTreeMap`, in addition to the upstream data-structure tests.

The public API is unchanged. Update this provenance and change list if the
vendored source is modified again.

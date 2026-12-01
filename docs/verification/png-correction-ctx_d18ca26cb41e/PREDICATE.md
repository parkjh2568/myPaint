# All-filter0 RGBA8 image path — local argument

Status: these are rejected diagnostic alternatives, not the final production source. The final
safe-hold format.ts is restored byte-for-byte to a7a5; its selected source/diff identity is the
applicable final argument. The observations below document why functional equivalence alone
was insufficient to accept the attempted optimization.

The proposed path runs only after all existing signature/chunk/CRC/header/profile/palette/type/interlace
checks, bounded inflation, exact inflated-length validation and the original pixel allocation.
For noninterlaced type6/depth8, the validated raw length is exactly height × (1 + width × 4).
The scan reads only each row's filter-byte position; any nonzero value, including invalid5/255,
falls back to the original a7a5 generic predictor/conversion body. Adam7 and all other types/depths
always execute that original body. Guard order and malformed stream outcomes are unchanged.

If every filter byte is0, the parent predictor is0 for every source byte. For standard Uint8Array
elements, `(x + 0) & 255 = x` for all256 values. Thus skipping that predictor loop leaves the row
bytes unchanged. Each row still uses raw.slice to own its copy and pixels.set to publish it into
the independently allocated output. The fast path's local pos starts0, skips one filter byte and
advances rowBytes each iteration, ending at the validated raw length. Output offset y×rowBytes is
the same noninterlaced RGBA8 placement as the parent's existing direct-copy branch.

The parent previous-row buffer would never influence a predictor when every filter is0; it has no
observable role once the fast path returns, so this path does not allocate/assign an unused previous.
For mixed rows previous ownership/updates remain exactly in the original generic body. A new literal
2×3 vector checks all-zero rows, a nonzero LAST row and an invalid LAST row, including short-row
error priority. Existing all-byte, alpha, input offset, independent output ownership, supported family,
BOM/project state and document/Redo checks remain applicable.

This argument assumes ordinary successful typed-array allocation/slice/set semantics and no replaced
intrinsics. It is not a universal proof of allocation-failure equivalence, every PNG, every runtime,
or any Native/OS/UI behavior. Existing pixel-allocation-failure and malformed/cancelled decode tests
still verify document/input preservation for their observed failure points. Performance requires
the separate paired empirical evidence; the algebra alone does not establish a speedup or absence
of a V8/GC interaction.

The common-exit refinement keeps the same eligibility/copy predicate but places the original
generic body in the else branch and uses only the parent's final return-object allocation site.
It does not return early from a second object-literal site. The old early-return and row-continue
diagnostic sources and adverse full-GC measurements remain in the new stage; neither is accepted.
Whether this shared output flow changes the measured source-shape interaction is an empirical
question, not a proved VM mechanism.

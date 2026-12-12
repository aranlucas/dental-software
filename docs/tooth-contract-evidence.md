# Tooth chart contract evidence

Actual trial business assembly SHA256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. No vendor execution or Windows UI observation was performed.

## Readable C# recovery

Isolated SDK10.0.401 arm64 and ILSpyCmd11.1.0.9782 now recover complete selected classes into ignored `.research/decompiled/`: Tooth1280 lines, ToothInitials242 lines and Sheets1139 lines. Exact output hashes are in `.research/evidence/ilspy-decompilation-manifest.json`. These are decompiler reconstructions, not original source or independently compiled equivalents. No decompiled vendor source is incorporated into Rust.

Reproduce with `DOTNET_ROOT="$PWD/.research/dotnet" .research/tools/ilspycmd --disable-updatecheck -t OpenDentBusiness.Tooth -r .research/extracted/assemblies .research/extracted/assemblies/OpenDentBusiness.dll`. Substitute the other type names for the other classes. Installer and tools are confined to ignored research paths; no shell profile changes. Official installation references: [Microsoft SDK install script](https://learn.microsoft.com/en-us/dotnet/core/tools/dotnet-install-script), [ILSpyCmd](https://github.com/icsharpcode/ILSpy/blob/master/ICSharpCode.ILSpyCmd/README.md).

The installed ILSpy's attempted `-il` with member/type selection began emitting broad assembly IL rather than bounded output. Those processes were stopped and partial files removed. For reliable bounded cross-checks use `.research/venv/bin/python .research/inspect-tooth-contract.py OpenDentBusiness.dll`; five methods with tokens, RVA, instruction operands and assembly identity are retained in `.research/evidence/OpenDentBusiness.dll-tooth-contract-cil.json` and `.txt`.

## IL-corroborated behavior

- `Tooth.IsValidDB` token0x06003dfc rejects null/empty, then checks regexes `^[A-T]$`, `^[A-T]S$`, and `^[1-9]\\d?$`. Letter checks appear atIL001c/0030. Numeric conversion isIL005f, upper limit32 at0066, and the alternate inclusive51–82 range at0079/007e. This identifies ordinary and supernumerary numbering candidates; exact .NET regex edge cases were not executed. Enamel now accepts canonical1–32/51–82/A–T/AS–TS in procedures, findings and document metadata; periodontal measurements remain restricted to ordinary permanent1–32.
- `GetMissingOrHiddenTeeth` token0x06003c00 tests initial-type values0/1, valid tooth ID, excludes supernumeraries and deduplicates. Validation/supernumerary calls at003b/004e and Contains at0062 precede Add at007f. Missing and hidden are separate vendor concepts.
- `GetPriTeeth` token0x06003c01 returns valid non-primary, non-supernumerary identifiers marked with primary state. C# shows this is a mapping on permanent positions, unlike our separate complete primary arch. Complete mixed-dentition rendering semantics remain to trace.
- `SetValueQuick` token0x06003bfa skips zero movement for a six-value initial-type set; C# resolves shiftM/shiftO/shiftB/rotate/tipM/tipB. IL checks zero at0008 and the embedded six-value set at0010–0021. Exact units and UI limits remain unverified.
- `AddMovement` token0x06003bfb ignores zero delta, inserts when absent and otherwise adds to movement. Addition at0095; zero-result comparison00a1–00a6; ClearValue00bc versus Update00c5. The generated search predicate is visible in C# but not separately IL-traced in this pass.

Sheets.GetSignatureKey C# agrees with the previous bounded IL findings: copy fields, sort only when all field IDs are positive, then delegate signature-key construction. See forms-signature-evidence.md.

## Implementation consequences

Keep the current schematic chart and explicit patient orientation, but do not label it full chart parity. Add future acceptance for supernumerary identifiers across procedures/findings/images, mixed primary/permanent positions, hidden versus missing states, independent tooth positioning with validated units and history, and restorative surface geometry. Do not infer healthy dentition from absent records. Claude's current visual redesign should not invent these backend capabilities.

## Rust identifier validation follow-up

`src/teeth.rs` centralizes canonical Universal identifiers. Procedures, findings and imaging metadata use it, preventing leading-zero or signed numeric variants from forming alternate IDs. Existing shared record normalization still trims surrounding whitespace before validation. No stored rows are rewritten; legacy noncanonical records require explicit correction if later validated.

Backend acceptance covers ordinary and supernumerary endpoints, gap ranges, invalid letters/case, leading zeros, signs and Unicode lookalikes across all three record types, plus real periodontal validation retaining its existing narrower scope. This does not add supernumerary arch positions or selectable primary/supernumerary periodontal measurements. The active Claude redesign is independent and has not been claimed to render extra teeth.

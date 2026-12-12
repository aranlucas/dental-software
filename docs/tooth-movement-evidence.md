# Tooth movement and chart annotation evidence

This is static analysis of the extracted trial binaries, not Windows execution or an API compatibility claim. No reconstructed vendor source is incorporated into Enamel.

## Artifacts and reproduction

- Main executable SHA256: `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007`.
- Business DLL SHA256: `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`.
- `.research/inspect-movement-ui.py OpenDental.exe`, run through `.research/venv/bin/python`, records16bounded method bodies in `.research/evidence/OpenDental.exe-movement-ui-cil.json` and `.txt`, with tokens, offsets, constants and resolved calls.
- ILSpyCmd reconstructed `OpenDentBusiness.ToothInitial` and `ToothInitialType` into ignored `.research/decompiled/`. Output hashes are added to `.research/evidence/ilspy-decompilation-manifest.json`. These outputs are reconstructions, not original source. Use the isolated SDK/tool invocation documented in [tooth-contract-evidence.md](tooth-contract-evidence.md).

The first eager metadata read produced dnfile compressed-integer warnings and was interrupted; the bounded extraction uses lazy CLR loading. The16method extraction completed. Retained outputs identify their original assembly hash.

## Record model

The recovered record includes patient ID, tooth identifier, initial type, single-precision movement value, drawing segment, drawing color, entry/edit timestamps and draw text. The enum distinguishes Missing0, Hidden1, Primary2, ShiftM3, ShiftO4, ShiftB5, Rotate6, TipM7, TipB8, Drawing9 and Text10. A hidden display state is not evidence of an extracted/missing tooth. Drawing and text are separate record types, not movement components.

Recovered text helpers encode a location and string with comma/semicolon delimiters; this is a vendor serialization detail. Enamel should use bounded structured coordinates/text, not copy this delimiter protocol. Exact drawing segment grammar remains untraced.

## UI operations corroborated by CIL

`ControlChart.butApplyMovements_Click`0x060020c1 checks six ValidDouble controls before writing. Each nonempty field is parsed through SIn.Float and applied with ToothInitials.SetValue to each selected tooth. Empty fields skip that component, distinguishing unspecified from explicit zero. The shiftM call isIL00bd; other components occur at010b,015b,01ab,01fb,024b. This is absolute assignment, unlike the increment buttons below.

| Handler tokens | Component | Stored delta per click |
|---|---|---:|
| 0x060020c4 / c5 | Rotate | −20 / +20 |
| 0x060020c6 / c7 | ShiftB | −2 / +2 |
| 0x060020c8 / c9 | ShiftM | −2 / +2 |
| 0x060020ca / cb | ShiftO | −2 / +2 |
| 0x060020cc / cd | TipB | −10 / +10 |
| 0x060020ce / cf | TipM | −10 / +10 |

All12increment handlers load their float constant atIL0059 and call AddMovement at005e inside selected-tooth iteration. These constants prove stored deltas only. Physical units, axis signs, handedness, renderer transforms, numeric limits, and whether values differ between chart renderers are **not established** by these methods. Do not label these increments millimetres or degrees solely from their values/names.

`butClearAllMovements_Click`0x060020c2 requests confirmation and clears only the six movement types for the patient. The ClearAllValuesForType calls areIL002b,003d,004f,0061,0073,0085. It does not clear Missing, Hidden, Primary, Drawing or Text in this handler. `butClearSelectedMovements_Click`0x060020c3 loops selected teeth and clears those same six components. Both refresh patient/chart state afterward. The separately retained FillMovementsAndHidden0x0600217c populates edit controls and chart-text lists; its complete multi-selection behavior has not yet been reconstructed.

The business AddMovement/zero-result behavior was previously corroborated in [tooth-contract-evidence.md](tooth-contract-evidence.md): zero delta is ignored, absent values inserted, existing values added, zero sum clears the value.

## Independent implementation requirements

The next Enamel implementation should distinguish display positioning from recorded findings and treatment. Preserve a correction history, authenticated actor, patient/tooth identity and concurrency revision. Support absolute assignment, relative adjustment and reset as explicit operations. A reset must affect only positioning; it must preserve findings, procedures, annotations and hidden/missing distinctions. Multi-tooth edits should validate all selected teeth and commit atomically.

Before claiming vendor movement parity, trace the renderer and UI labels/limits to establish component units and axis mappings. If the independent schematic supports only2D translation/rotation, label its coordinates explicitly and retain3D tipping/occlusal displacement as outstanding requirements. Never imply physical measurements or orthodontic prediction from arbitrary screen offsets. Clinical validation of geometric accuracy remains outstanding.

Annotation work should use a versioned coordinate frame tied to the saved chart view/dentition and preserve the context at capture. Patient switching, view changes, layout scaling, printing and stale edits need acceptance coverage. Native drawings/text are not implemented merely because image annotations exist elsewhere in Enamel.

## Renderer follow-up

The libraries were present in the inner CAB; they had not been selected in earlier extraction. Extracted exact unsuffixed entries using `cabextract -q -F <name> -d .research/extracted/assemblies .research/extracted/setup/cab-0.cab .research/extracted/setup/cab-1.cab`:

- WpfOD.dll25.3.48.0 SHA256 `53fd64cba82639d7be97c0ded438c472f38d856adfca14796e84170f7fda40fc`.
- SparksToothChart.dll4.7.1.0 SHA256 `15810322a874bfc56d5cedf4aa0d0fc44bccbcf6d2f417ce636e04fbbcafe1f7`.

Seven selected reconstructed classes and their hashes are recorded in `.research/evidence/chart-renderer-decompilation-manifest.json`. Raw vendor reconstructions remain ignored. Some DirectX C# output reports unknown result types due to missing dependencies; the important transforms were therefore checked against bounded CIL instead of relying on the decompiler alone. `.research/inspect-movement-renderer.py SparksToothChart.dll` emits5methods to `.research/evidence/SparksToothChart.dll-movement-renderer-cil.json`/`.txt`.

ToothChartRelay dispatches movement either to Sparks3DInterface or ToothChartWrapper. The wrapper's MoveTooth0x060000bb adds all six supplied values to its render-time tooth fields. This must not be confused with persistence semantics: loading absolute stored movement into freshly reset render data can still use additive render operations. The complete chart reconstruction cycle and newer Sparks3D implementation remain untraced.

DirectX ToothTranslationMatrix0x0600006c passes the following components to SharpDX.Matrix.Translation (callsIL0033/004d/0076/0091):

| Quadrant | x | y | z |
|---|---:|---:|---:|
| Upper right | +ShiftM | −ShiftO | +ShiftB |
| Lower right | +ShiftM | +ShiftO | +ShiftB |
| Upper left | −ShiftM | −ShiftO | +ShiftB |
| Lower left | −ShiftM | +ShiftO | +ShiftB |

ToothRotationMatrix0x0600006d multiplies stored angles byπ and divides by180 before RotationZ/RotationX/RotationY. For example the upper-right branch loadsπ atIL0036,180 at0041, calls RotationZ at0047; its RotationX/Y calls are0066/0084. This establishes **degree-valued rotation/tipping inputs for this DirectX path**, resolving that portion of the earlier uncertainty.

| Quadrant | RotationZ input | RotationX input | RotationY input |
|---|---:|---:|---:|
| Upper right | +TipM | −TipB | +Rotate |
| Lower right | −TipM | +TipB | −Rotate |
| Upper left | −TipM | −TipB | +Rotate |
| Lower left | +TipM | +TipB | −Rotate |

The returned product is RotationY × RotationX × RotationZ (multiply callsIL01b8/01be), followed by translation in ToothRotationAndTranslationMatrix0x0600006e (multiplyIL000e). These are vendor matrix products; their application to Enamel'sSVG transforms requires an independent coordinate mapping, not direct string translation.

ToothChartData.GetNumberRecMm0x06000029 adds/subtracts ShiftM according to side before pixel conversion. Its name and ScaleMmToPix association suggest a millimetre model coordinate, but naming alone does not prove calibration, model dimensions, or equivalence across renderers. This pass does not yet establish numeric bounds, physical accuracy, camera/model scale, actual UI runtime behavior, or the newer3D rendering path. It therefore does not establish full vendor movement parity.

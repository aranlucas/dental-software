# Open Dental trial: initial static evidence ledger

Research date: 2026-10-12. Scope: local static inspection of the public evaluation download and public documentation to inform an independently implemented Rust application. No installer or target application was executed. No application source code was copied.

## Tooling and provenance

REA CLI `rea --version` reports **6.4.0**. The installed instructions are `/Users/lucas/.agents/skills/reverse-engineer-anything/SKILL.md` (skill metadata version 37). Installing the skill alone does not imply an MCP server or native analysis engines are configured. This investigation successfully used the existing CLI's portable managed static provider; no Ghidra, IDA, Windows runtime, or database server was needed.

A local `.research/venv` contains `olefile` for reading MSI compound streams. Homebrew `cabextract` **1.11** was installed as a focused archive extraction dependency after macOS `bsdtar` failed on CAB payload extraction with `Invalid CFDATA`. Raw outputs and binaries are retained under ignored `.research/`, separate from application source.

The [trial page](https://opendental.com/site/trial.html) linked `TrialDownload-25-3-48.exe` on the research date. It describes a non-expiring evaluation with fictional demo data, a 30-patient limit, temporary procedure codes, and unavailable API/eServices. These are documentation claims, not runtime observations.

## Artifact identity

SHA-256 values, computed locally:

| Artifact | SHA-256 |
|---|---|
| TrialDownload-25-3-48.exe | `b892db0d3b2fc0947fa25fe4fc07c2e81815d70119f72e7abf1f8b9b0671bcb9` |
| nested OpenDental.msi | `4fb799e2184ac174c54929d6b4a8f0a9749108836cbeec653497477a191bccfc` |
| embedded primary CAB | `4727fe95c35b3460c69535a19f9df844b835cf24697a09fa93431eb945f66431` |
| OpenDental.exe | `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007` |
| OpenDentBusiness.dll | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |
| OpenDentalInstaller.exe | `d9fefd875d82b391d981a53fe412f6c8da7481c828e8e173aa1626c722a16e27` |

Extraction chain: outer self-extracting archive → `Release/Open Dental Setup/Setup.exe` → `OpenDental.msi` → compound-file stream with `MSCF` signature → CAB → selected assemblies. MSI streams were read without executing Windows Installer. Selected assembly extraction used `cabextract -F`.

Inventories: `.research/archive-files.txt`, `.research/setup-files.txt`, `.research/cab-files.txt`. Hashes: `.research/evidence/container-sha256.txt`.

## Findings and boundaries

1. **Observed: managed application identity.** `OpenDental.exe` is an 18,302,232-byte PE with assembly identity `OpenDental`, version `25.3.48.0`, and target framework `.NETFramework,Version=v4.8`. Identity inspection reports 4,081 TypeDef rows and 32,127 MethodDef rows. These are metadata counts, not feature counts. Evidence: `ev_600da5e4bf68001bea535357cd8563a4b4ec6059c7b3301916a3e172cc8bd6a6`, `.research/evidence/opendental-identity.json`.

2. **Observed: installer framework and entry surface.** `OpenDentalInstaller.exe` has assembly version `10.11.10.0`, target framework 4.8, and managed architecture AnyCPU. Installer members include `MySQL`, `MariaDB`, `FormMain`, `FormMysqlCredentials`, and methods `CheckDatabaseHelper` (`0x0600001e`) and `TryInstallService` (`0x06000021`). These names and CIL anchors establish static implementation surfaces; they do not prove installation outcomes. Identity evidence: `ev_f90c346394c3a1ea7cc35fe60dfefd7d31805be9ec18399dee4487ec7ca51287`. Member evidence: `ev_45996e0fa22ec36ad2142a38e697c399c9dfc9fa76d3df8445aa949142907c19`. Files: `.research/evidence/installer-identity.json`, `installer-members.json`. Member coverage is explicitly partial.

3. **Observed: distribution inventory.** Outer package paths include blank and demo database files and a MariaDB MSI. Inner CAB paths include application, business, API service, eConnector, email, cloud, and replication assemblies. **Inference:** these names suggest distinct integration/service subsystems. Their operational behavior and availability are unknown without deeper inspection. The inventory alone does not demonstrate implemented feature parity or active network communication.

4. **Observed limitation: business metadata budget.** `OpenDentBusiness.dll` is 20,275,712 bytes. REA identity returns partial coverage and the exact issue `Managed metadata exceeds the 67108864 byte representation budget`. Assembly identity, version, and member behavior were not established. Evidence: `ev_1071f6f3d5821462dbf9fda4903ad033b5df23b44dd3c00c88d69c49d41a700e`, `.research/evidence/business-identity.json`. Member inspection has unavailable coverage in `business-members.json`.

5. **Observed limitation: main application member budget.** `inspect-managed-members` also exceeds the same representation budget for `OpenDental.exe`, despite successful identity inspection. Evidence: `ev_75b51d1dad62fdc34c5cf1139d99128fe4fcf3e7f493f099fdebcb6f0cd5cd11`, `.research/evidence/opendental-members.json`. No business calculation or chart-state transition has been reconstructed from these members. Repeating identical calls will not resolve this limit.

## Reproduce successful managed analysis

```sh
rea inspect-managed-artifact .research/extracted/assemblies/OpenDental.exe --format json
rea inspect-managed-artifact .research/extracted/Release/OpenDentalInstaller.exe --format json
rea inspect-managed-members .research/extracted/Release/OpenDentalInstaller.exe --format json
```

The original investigation preserved complete CLI JSON envelopes rather than truncated tool previews. Evidence IDs belong to these exact artifacts; metadata tokens are build-local.

## Remaining questions

- **Answered:** identify trial and nested packaging; recover selected assemblies; establish application version/framework; install and use REA's supported static route.
- **Partially answered:** product feature inventory. [features.md](features.md) covers all seven public module overview pages, but the public Quick Manual is abridged.
- **Unresolved:** runtime workflows, clinical/financial algorithms, detailed database relationships, reporting, setup/preferences, integrations, and full-product acceptance tests.
- **Follow-up completed:** a bounded `dnfile 0.18.0` reader extracted 20 domain types and 664 field declarations without reading method bodies. See [domain-evidence.md](domain-evidence.md) for exact tokens/signatures and limitations. This resolves declaration discovery, not behavioral reconstruction. A Windows test environment with fictional data is still required for actual trial UI observations.

The Rust application is an independent implementation. Product design choices and tests must be labeled separately from observed Open Dental behavior. Full feature parity is not established by this investigation.

## API follow-up

The later pass progressed from declarations to actual API method instructions: [api-research.md](api-research.md) records request/auth parsing, appointment dispatch and update evidence, response conversion, and HTTP service behavior. This remains static analysis; no target execution or API requests were performed.

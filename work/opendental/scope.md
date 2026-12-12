# Case Scope

## meta
- case_id: opendental
- created: 2026-10-12T18:43:32-07:00
- operator: local
- project_root: /Users/lucas/.t3/projects/dental-software
- primary_skill: dotnet-reverse/SKILL.md
- primary_id: R5
- lead_role: lead
- specialist_roles: []
- hint: Open Dental .NET C# assembly static reverse engineering
- preset: none

## auth
- status: granted
- basis: lab_only
- evidence_of_auth: User requested analysis of public evaluation download and independent Rust implementation; local static analysis and public documentation only
- MUST NOT proceed if status != granted

## in_scope
- assets:
  - https://opendental.com/site/trial.html
  - https://opendental.com/site/quickmanual.html
  - https://opendental.com/site/0_appointments.html
  - https://opendental.com/site/0_family.html
  - https://opendental.com/site/0_account.html
  - https://opendental.com/site/0_treatmentplan.html
  - https://opendental.com/site/0_chart.html
  - https://opendental.com/site/0_images.html
  - https://opendental.com/site/0_manage.html
  - https://opendental.com/site/0_setup.html
  - https://opendental.com/site/programlinks.html
  - https://opendental.com/site/0_reports.html
  - https://opendental.com/site/eservices.html
  - https://opendental.com/site/0_appointmenttypes.html
  - https://opendental.com/site/0_feeschedules.html
  - https://opendental.com/site/0_schedule.html
  - https://opendental.com/site/0_security.html
  - https://opendental.com/site/0_reporttreatfinder.html
  - https://opendental.com/site/eclipboard.html
  - https://opendental.com/site/patientportal.html
  - https://opendental.com/site/webforms.html
  - https://opendental.com/site/paymentportal.html
  - https://www.dentrix.com/dental-solutions/dentrix-packages-and-suites/
  - https://www.dentrix.com/dental-solutions/dental-insurance-billing-and-collections/
  - https://www.dentrix.com/dental-solutions/charting-imaging-and-clinical-ai/
  - https://www.dentrix.com/dental-solutions/marketing-and-patient-experience/
  - https://www.dentrix.com/dental-solutions/practice-data-and-analytics/
  - https://www.dentrix.com/dental-solutions/office-it-management-and-support/
  - https://www.dentrix.com/dental-solutions/dentrix-connected-care-essentials/
  - .research/downloads/TrialDownload-25-3-48.exe
  - .research/extracted/Release/OpenDentalInstaller.exe
  - .research/extracted/Release/Open Dental Setup/Setup.exe
  - .research/extracted/setup/OpenDental.msi
  - .research/extracted/setup/cab-0.cab
  - .research/extracted/setup/cab-1.cab
  - .research/extracted/assemblies/OpenDental.exe
  - .research/extracted/assemblies/OpenDentBusiness.dll
  - .research/extracted/assemblies/ODApi.dll
  - .research/extracted/assemblies/OpenDentalAPIService.exe
  - .research/extracted/assemblies/OpenDentBusiness.WebApis.dll
  - https://opendental.com/site/apiappointments.html
  - https://opendental.com/site/apilocal.html
- surfaces: [public_documentation, local_installer_archives, local_managed_metadata]
- activities:
  - Read public evaluation documentation
  - Inventory and hash downloaded public trial artifacts
  - Extract selected archives and assemblies locally without executing targets
  - Read managed assembly identity and declaration metadata
  - Decode selected packaged API CIL instructions and literal string transforms offline
  - Trace extracted dispatch instructions with bounded synthetic inputs without invoking target methods
  - Preserve evidence and describe independent implementation requirements

## out_of_scope
- assets: []
- activities: [dos, phishing_real_users, unrestricted_exfil, target_execution, customer_only_documentation, patient_data_access, license_bypass]

## network_profile
- mode: authorized_target_only
- notes: |
    offline | lab_only | authorized_target_only | unrestricted_lab
    Change mode only after auth.status = granted.
    Presets: offline-sample | ctf-public | own-system

## deliverables
- report: true
- field_journal: true
- diagrams: true
- timeline: true

## constraints
- timebox: {}
- stealth: low
- data_handling: anonymize

## signoff
- ready_for_act: true
- checklist:
  - [x] auth.status = granted
  - [x] in_scope.assets non-empty OR offline sample path set
  - [x] network_profile.mode chosen
  - [x] out_of_scope reviewed
  - [ ] roles assigned (see skills/ops/role-map.md)

## ops_refs
- skills/ops/scope-contract.md
- skills/ops/evidence-finding-path.md
- skills/ops/role-map.md
- skills/ops/timeline-workitem.md
- skills/ops/IDENTITY.md

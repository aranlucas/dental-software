# Enlarged live chart

The dentition toolbar offers **Enlarge chart**. This hides the navigation sidebar, gives the chart and tooth inspector the full workspace width and adds a 100–200% chart-size slider. The patient header remains visible. Large charts scroll inside a bounded viewport rather than widening the page. Narrow layouts place the inspector below the chart.

Tooth selection, dentition/view selection, procedure layers and existing inspector actions use the same live records. Enlargement makes no API writes. **Exit enlarged chart** or Escape returns to normal size while retaining the selected tooth. Escape does not close enlargement while a dialog is open. Patient changes, leaving Chart, opening a captured annotation/print review and logout reset enlargement. Print CSS returns the chart to a page-width layout.

Admin, clinician and read-only staff can enlarge. The read-only UI action allowlist was also corrected to expose authorized clinical print review and saved-chart PNG export. Mutation actions remain hidden and backend authorization is unchanged.

Verification: JavaScript syntax and 12 Node regressions passed across the run, including a new read-only visibility regression for view/export versus mutation controls. The desktop debug bundle rebuilt. An isolated browser fixture expanded a 630px chart to 1269px at 150%, selected tooth 8, confirmed no page overflow and exited while retaining selection. Trusted Escape reset enlargement; switching patients also reset it. A real read-only session opened enlargement and clinical print review with visible print controls. No backend change was made. The fixture used a separate database.

Native print-dialog output, physical printer fidelity and full vendor chart equivalence remain open.

# Dentrix reference comparison

Research date: 2026-10-12. Seven public pages reviewed: the user-supplied packages page and six linked solution summaries. This is product inspiration and requirements discovery, not a compatibility claim or a plan to reproduce Dentrix branding, code, or clinical algorithms.

## Package grouping actually observed

The [packages page](https://www.dentrix.com/dental-solutions/dentrix-packages-and-suites/) exposes its comparison in a `data-model` JSON attribute on `.js-product-comparison-mount`, even though the readable web extraction omits it.

- **Dentrix Essentials:** eligibility/claims processing and billing/payments are checked.
- **Dentrix Pro:** those categories plus Patient Forms, Patient Engage, and Practice Growth are checked.
- **Dentrix Accelerate:** all those categories plus Eligibility Pro, Clinical Technology Suite, and Profitability Insights Suite are checked.
- **All three:** Connected Care Essentials is labeled required; TechCentral IT Support and Dental Practice Consulting are labeled add-ons.
- **Digital Presence Essentials & Pro:** no checkmark appears for any package. This does not establish whether it can be purchased separately or its commercial terms.

No numeric prices were found in this comparison. Package membership does not prove every subfeature is available in every version or deployment. The packages page is a sales grouping, not an executable acceptance specification.

Evidence: `.research/dentrix-packages.html`, SHA-256 `7e575bbe807145ec2acd758a2ed6b24c9b6f4761178d0e73645d26c4ca7613a1`; parsed payload `.research/evidence/dentrix-packages-model.json`. The source HTML was read without executing page scripts.

## Functional groups and implications

**Revenue cycle:** Dentrix groups Eligibility & Claims Processing separately from Billing and Payments. It describes payer eligibility connections, electronic claims, ERA posting, online/in-person payment channels, stored payment methods, and automatic ledger posting. These involve external financial and payer services, not just local record forms. [Insurance, billing and collections](https://www.dentrix.com/dental-solutions/dental-insurance-billing-and-collections/).

For Enamel, coverage and claim records are only the starting point. Prioritize auditable benefits verification, claim validation/status history, attachment association, and payment allocation/reconciliation. Separate internal prepared/recorded states from successful external submission or settlement. Integration adapters need explicit credentials, sandbox validation, idempotency, and error handling; a local button must not imply payer acceptance.

**Clinical:** the Clinical Technology Suite page describes image-assisted caries detection and voice-generated SOAP notes/narratives. Voice capture of periodontal measurements and chart findings is explicitly marked coming soon. These are marketing descriptions, not independent measurements of diagnostic accuracy. [Charting, imaging and clinical AI](https://www.dentrix.com/dental-solutions/charting-imaging-and-clinical-ai/).

For Enamel, build reliable image/document association and clinician-authored charting first. An optional future integration should retain original images, provenance, review decisions, and the distinction between a suggestion and an accepted clinical record. Diagnostic AI is not being implemented or clinically validated in this work.

**Patient experience:** Dentrix separates Digital Presence (websites, search visibility, reviews), Practice Growth (online and multi-location booking), Patient Engage (messages/campaigns), and Forms (digital intake and record updates). Website design and SEO include services beyond the practice application. [Marketing and patient experience](https://www.dentrix.com/dental-solutions/marketing-and-patient-experience/).

For Enamel, add patient-facing booking with controlled availability, intake review, communication preferences, delivery states, and recall outreach. Treat marketing-provider integrations as optional extensions. Merely storing a message is not delivering it; accepting intake data should not silently overwrite trusted records.

**Analytics:** Profitability Insights covers dashboards, scheduled/custom reports, revenue/collections/scheduling, and multiple locations. The same solution area includes API Exchange integrations and consulting/training. [Practice data and analytics](https://www.dentrix.com/dental-solutions/practice-data-and-analytics/).

For Enamel, define each metric against ledger and appointment events before adding visualizations: gross/net production, collections, receivable changes, cancellation/no-show rates, and treatment conversion. Reconcile displayed totals to source records. Multi-location aggregation requires explicit clinic identity and permission boundaries. Consulting services are not implemented by adding a dashboard.

**Operations:** TechCentral's workstation/backup suite, managed infrastructure, hardware subscriptions, and cybersecurity offerings are operational services. [Office IT management and support](https://www.dentrix.com/dental-solutions/office-it-management-and-support/). Enamel's downloadable SQLite backup addresses a small software capability; it does not provide managed backups, disaster recovery operations, endpoint protection, or hardware support.

**Required service layer:** Connected Care Essentials describes support, updates, imaging with image-quality assessment, post-exam voice notes, and a support assistant. The page ties embedded imaging to Dentrix version 25.5 or newer. [Connected Care Essentials](https://www.dentrix.com/dental-solutions/dentrix-connected-care-essentials/). This reinforces keeping product version, optional integrations, and service entitlements explicit rather than equating one package name with a static feature list.

## Scope and remaining uncertainty

The existing [feature inventory](features.md) remains the implementation backlog; the [acceptance scenarios](acceptance.md) remain the verification boundary. Dentrix's commercial tiers provide useful grouping, but do not replace the Open Dental workflow inventory or establish complete feature parity. Provider contracts, API details, regional availability, licensing, pricing, and actual runtime behavior were not inspected. Claimed performance percentages and testimonials were not adopted as acceptance targets.

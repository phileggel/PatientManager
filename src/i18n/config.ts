import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import bankEn from "./locales/en/bank.json";
import commonEn from "./locales/en/common.json";
import dashboardEn from "./locales/en/dashboard.json";
import dbBackupEn from "./locales/en/db-backup.json";
import diagnosticReportEn from "./locales/en/diagnostic-report.json";
import excelImportEn from "./locales/en/excel-import.json";
import fundEn from "./locales/en/fund.json";
import fundPaymentEn from "./locales/en/fund-payment.json";
import fundPaymentMatchEn from "./locales/en/fund-payment-match.json";
import importModalEn from "./locales/en/import-modal.json";
import managementModalEn from "./locales/en/management-modal.json";
import overpaymentEn from "./locales/en/overpayment.json";
import patientEn from "./locales/en/patient.json";
import procedureEn from "./locales/en/procedure.json";
import procedureTypeEn from "./locales/en/procedure-type.json";
import statementCopyEn from "./locales/en/statement-copy.json";
import bankFr from "./locales/fr/bank.json";
import commonFr from "./locales/fr/common.json";
import dashboardFr from "./locales/fr/dashboard.json";
import dbBackupFr from "./locales/fr/db-backup.json";
import diagnosticReportFr from "./locales/fr/diagnostic-report.json";
import excelImportFr from "./locales/fr/excel-import.json";
import fundFr from "./locales/fr/fund.json";
import fundPaymentFr from "./locales/fr/fund-payment.json";
import fundPaymentMatchFr from "./locales/fr/fund-payment-match.json";
import importModalFr from "./locales/fr/import-modal.json";
import managementModalFr from "./locales/fr/management-modal.json";
import overpaymentFr from "./locales/fr/overpayment.json";
import patientFr from "./locales/fr/patient.json";
import procedureFr from "./locales/fr/procedure.json";
import procedureTypeFr from "./locales/fr/procedure-type.json";
import statementCopyFr from "./locales/fr/statement-copy.json";

// `VITE_LOCALE` is read from `.env.<mode>` files at build time:
//   - `.env.test` (vitest)              → "en" — invariant for unit tests
//   - `.env.e2e`  (vite build --mode e2e) → "en" — invariant for WebDriver E2E
//   - prod / dev (no override)          → undefined → falls back to "fr"
// See `docs/e2e-rules.md` E12 (mode-based gating).
const initialLng = import.meta.env.VITE_LOCALE ?? "fr";

i18n.use(initReactI18next).init({
  lng: initialLng,
  fallbackLng: "en",
  defaultNS: "common",
  ns: [
    "common",
    "patient",
    "fund",
    "fund-payment",
    "procedure",
    "procedure-type",
    "bank",
    "fund-payment-match",
    "dashboard",
    "excel-import",
    "db-backup",
    "diagnostic-report",
    "import-modal",
    "management-modal",
    "overpayment",
    "statement-copy",
  ],
  resources: {
    fr: {
      common: commonFr,
      patient: patientFr,
      fund: fundFr,
      "fund-payment": fundPaymentFr,
      procedure: procedureFr,
      "procedure-type": procedureTypeFr,
      bank: bankFr,
      "fund-payment-match": fundPaymentMatchFr,
      dashboard: dashboardFr,
      "excel-import": excelImportFr,
      "db-backup": dbBackupFr,
      "diagnostic-report": diagnosticReportFr,
      "import-modal": importModalFr,
      "management-modal": managementModalFr,
      overpayment: overpaymentFr,
      "statement-copy": statementCopyFr,
    },
    en: {
      common: commonEn,
      patient: patientEn,
      fund: fundEn,
      "fund-payment": fundPaymentEn,
      procedure: procedureEn,
      "procedure-type": procedureTypeEn,
      bank: bankEn,
      "fund-payment-match": fundPaymentMatchEn,
      dashboard: dashboardEn,
      "excel-import": excelImportEn,
      "db-backup": dbBackupEn,
      "diagnostic-report": diagnosticReportEn,
      "import-modal": importModalEn,
      "management-modal": managementModalEn,
      overpayment: overpaymentEn,
      "statement-copy": statementCopyEn,
    },
  },
  interpolation: {
    escapeValue: false, // React already escapes values
  },
});

export default i18n;

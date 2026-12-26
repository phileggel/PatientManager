//! Whose each patient and each row of a workbook is, among the patients recorded
//! before the import (EXI-031 to EXI-035, EXI-080 to EXI-084).

use std::collections::{HashMap, HashSet};

use crate::context::patient::Patient;
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::dto::ParseExcelResponse;
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::excel_codec::{ExcelPatient, ExcelProcedure, SkipReason};

/// Two names are the same once trimmed and lowercased (EXI-080).
fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The name a `"{name} (code: …)"` key was made from (EXI-030C).
fn name_before_code(key: &str) -> Option<&str> {
    let (name, _) = key.strip_suffix(')')?.rsplit_once(" (code: ")?;
    Some(name)
}

/// The patients recorded before the import, by what a workbook names them with.
struct Recorded<'a> {
    by_ssn: HashMap<&'a str, &'a str>,
    by_name: HashMap<String, Vec<&'a Patient>>,
    /// Those kept as `"{name} (code: …)"`, by that name.
    by_coded_name: HashMap<String, Vec<&'a str>>,
}

impl<'a> Recorded<'a> {
    fn new(patients: &'a [Patient]) -> Self {
        let mut recorded = Self {
            by_ssn: HashMap::new(),
            by_name: HashMap::new(),
            by_coded_name: HashMap::new(),
        };
        for patient in patients {
            if let Some(ssn) = ssn_of(patient) {
                recorded.by_ssn.entry(ssn).or_insert(&patient.id);
            }
            let Some(key) = patient.name.as_deref().map(name_key) else {
                continue;
            };
            if let Some(name) = name_before_code(&key) {
                let coded = recorded.by_coded_name.entry(name.to_string());
                coded.or_default().push(&patient.id);
            }
            recorded.by_name.entry(key).or_default().push(patient);
        }
        recorded
    }

    fn named(&self, key: &str) -> &[&'a Patient] {
        self.by_name.get(key).map_or(&[], Vec::as_slice)
    }

    fn holder_of(&self, ssn: &'a str) -> Person<'a> {
        let id = self.by_ssn.get(ssn);
        id.map_or(Person::Ssn(ssn), |id| Person::Recorded(id))
    }
}

fn ssn_of(patient: &Patient) -> Option<&str> {
    patient.ssn.as_deref().filter(|ssn| !ssn.is_empty())
}

/// One of the persons a name can be (EXI-034).
#[derive(Clone, PartialEq, Eq, Hash)]
enum Person<'a> {
    Recorded(&'a str),
    /// The holder of an SSN no record has.
    Ssn(&'a str),
    /// The key of a `"{name} (code: …)"` of the workbook that no record has.
    Code(String),
    /// The workbook's patient of that name, without an SSN.
    WithoutSsn,
}

/// The workbook's patients, by what the rows name them with.
struct Workbook<'a> {
    /// EXI-035 — false when the monthly rows gave the patients.
    listed: bool,
    by_ssn: HashMap<&'a str, &'a ExcelPatient>,
    without_ssn: HashMap<String, &'a ExcelPatient>,
    /// The SSNs of the patients of a name.
    ssns_of_name: HashMap<String, HashSet<&'a str>>,
    /// The `"{name} (code: …)"` keys, by that name.
    codes_of_name: HashMap<String, Vec<String>>,
    /// The valid SSNs of the monthly rows of a name.
    ssns_of_rows: HashMap<String, HashSet<&'a str>>,
}

impl<'a> Workbook<'a> {
    fn new(parsed: &'a ParseExcelResponse) -> Self {
        let mut workbook = Self {
            listed: parsed.patients_listed,
            by_ssn: HashMap::new(),
            without_ssn: HashMap::new(),
            ssns_of_name: HashMap::new(),
            codes_of_name: HashMap::new(),
            ssns_of_rows: HashMap::new(),
        };
        for patient in &parsed.patients {
            let key = name_key(&patient.name);
            if !patient.ssn.is_empty() {
                workbook.by_ssn.insert(&patient.ssn, patient);
                let ssns = workbook.ssns_of_name.entry(key).or_default();
                ssns.insert(&patient.ssn);
                continue;
            }
            if let Some(name) = name_before_code(&key) {
                let codes = workbook.codes_of_name.entry(name.to_string());
                codes.or_default().push(key.clone());
            }
            workbook.without_ssn.insert(key, patient);
        }
        for row in &parsed.row_ssns {
            let ssns = workbook.ssns_of_rows.entry(name_key(&row.name));
            ssns.or_default().insert(&row.ssn);
        }
        workbook
    }
}

/// Who a name of the workbook is.
struct NamedPersons<'a> {
    /// EXI-034
    persons: HashSet<Person<'a>>,
    /// EXI-083 — who takes the rows whose SSN nobody holds; `None` when nobody can.
    unknown_ssn: Option<Person<'a>>,
    /// EXI-082 — a row of that name has the SSN of a record, and no patient of the
    /// workbook holds it.
    ssn_on_record: bool,
}

impl<'a> NamedPersons<'a> {
    fn new(key: &str, workbook: &Workbook<'a>, recorded: &Recorded<'a>) -> Self {
        let empty = HashSet::new();
        let row_ssns = workbook.ssns_of_rows.get(key).unwrap_or(&empty);
        let has_patient_without_ssn = workbook.without_ssn.contains_key(key);
        let mut unheld = Vec::new();
        let mut ssn_on_record = false;
        for ssn in row_ssns
            .iter()
            .filter(|s| !workbook.by_ssn.contains_key(*s))
        {
            match recorded.holder_of(ssn) {
                Person::Recorded(_) => ssn_on_record = true,
                _ => unheld.push(*ssn),
            }
        }
        // EXI-035 — in a workbook that lists no patient, such an SSN is of a sheet not read:
        // it makes a patient of nobody when the name is already somebody else's.
        let is_somebody_else = workbook.ssns_of_name.contains_key(key)
            || workbook.codes_of_name.contains_key(key)
            || recorded.by_coded_name.contains_key(key);
        let can_be_created = has_patient_without_ssn && (workbook.listed || !is_somebody_else);
        // EXI-083
        let unknown_ssn = match (unheld.as_slice(), recorded.named(key)) {
            ([_], []) if can_be_created => Some(Person::WithoutSsn),
            ([_], [only]) if has_patient_without_ssn && ssn_of(only).is_none() => {
                Some(Person::Recorded(&only.id))
            }
            _ => None,
        };

        let mut persons = HashSet::new();
        // The workbook's patients, then its rows, then the records (EXI-034).
        for ssn in workbook.ssns_of_name.get(key).unwrap_or(&empty) {
            persons.insert(recorded.holder_of(ssn));
        }
        for code in workbook.codes_of_name.get(key).into_iter().flatten() {
            if recorded.named(code).is_empty() {
                persons.insert(Person::Code(code.clone()));
            }
        }
        let lists_another = !persons.is_empty() || workbook.codes_of_name.contains_key(key);
        if workbook.listed && has_patient_without_ssn && lists_another {
            persons.insert(Person::WithoutSsn);
        }
        for ssn in row_ssns {
            persons.insert(match &unknown_ssn {
                Some(person) if unheld.contains(ssn) => person.clone(),
                _ => recorded.holder_of(ssn),
            });
        }
        for patient in recorded.named(key) {
            persons.insert(match ssn_of(patient) {
                Some(ssn) => recorded.holder_of(ssn),
                None => Person::Recorded(&patient.id),
            });
        }
        for id in recorded.by_coded_name.get(key).into_iter().flatten() {
            persons.insert(Person::Recorded(id));
        }
        Self {
            persons,
            unknown_ssn,
            ssn_on_record,
        }
    }

    /// Whether the workbook's patient of that name without an SSN is created, no
    /// record having the name: nobody else can be them, or they are listed as one of
    /// several (EXI-033, EXI-035, EXI-080), unless their rows go to a record (EXI-082).
    fn creates_patient(&self, listed: bool) -> bool {
        self.unknown_ssn.is_some()
            || self.persons.is_empty()
            || (listed && self.persons.len() > 1 && !self.ssn_on_record)
    }
}

/// The patients a name's rows go to, by their id.
struct NameTargets {
    /// EXI-033 — `None` when the name can be several persons.
    by_name: Option<String>,
    /// EXI-083
    by_unknown_ssn: Option<String>,
}

/// The patients of a workbook, once compared with the recorded ones.
pub(super) struct ResolvedPatients<'a> {
    pub rows: RowPatients<'a>,
    /// The ones to create.
    pub new: Vec<Patient>,
    pub reused: u32,
}

/// The patient of each row.
pub(super) struct RowPatients<'a> {
    by_temp_id: HashMap<&'a str, &'a ExcelPatient>,
    /// The valid SSN of each row that has one, by sheet and row.
    row_ssns: HashMap<(&'a str, u32), &'a str>,
    recorded: Recorded<'a>,
    /// `temp_id` → id, for the patients with one id.
    ids: HashMap<&'a str, String>,
    names: HashMap<String, NameTargets>,
}

/// EXI-080 — the workbook's patients, each found among `recorded` or to create.
pub(super) fn resolve_patients<'a>(
    parsed: &'a ParseExcelResponse,
    recorded: &'a [Patient],
) -> Result<ResolvedPatients<'a>, ExcelImportError> {
    let recorded = Recorded::new(recorded);
    let workbook = Workbook::new(parsed);
    let mut ids: HashMap<&str, String> = HashMap::new();
    let mut new = Vec::new();
    let mut reused = 0;
    let mut persons_by_name = HashMap::new();

    for patient in &parsed.patients {
        let key = name_key(&patient.name);
        let named = NamedPersons::new(&key, &workbook, &recorded);
        let (existing, is_created) = if patient.ssn.is_empty() {
            match recorded.named(&key) {
                [] => (None, named.creates_patient(workbook.listed)),
                [only] => (Some(only.id.as_str()), false),
                _ => (None, false),
            }
        } else {
            let id = recorded.by_ssn.get(patient.ssn.as_str()).copied();
            (id, id.is_none())
        };
        if let Some(id) = existing {
            reused += 1;
            ids.insert(&patient.temp_id, id.to_string());
        } else if is_created {
            let created = new_patient(patient)?;
            ids.insert(&patient.temp_id, created.id.clone());
            new.push(created);
        }
        persons_by_name.insert(key, named);
    }

    let id_of = |key: &str, person: &Person| -> Option<String> {
        let patient = match person {
            Person::Recorded(id) => return Some(id.to_string()),
            Person::Ssn(ssn) => workbook.by_ssn.get(ssn),
            Person::Code(code) => workbook.without_ssn.get(code),
            Person::WithoutSsn => workbook.without_ssn.get(key),
        }?;
        ids.get(patient.temp_id.as_str()).cloned()
    };
    let names = persons_by_name
        .into_iter()
        .map(|(key, named)| {
            let mut persons = named.persons.iter();
            let by_name = match (persons.next(), persons.next()) {
                (None, _) => id_of(&key, &Person::WithoutSsn),
                (Some(only), None) => id_of(&key, only),
                _ => None,
            };
            let by_unknown_ssn = named.unknown_ssn.as_ref().and_then(|p| id_of(&key, p));
            let targets = NameTargets {
                by_name,
                by_unknown_ssn,
            };
            (key, targets)
        })
        .collect();

    tracing::info!(target: BACKEND, created = new.len(), reused, "Patients resolved");
    let rows = RowPatients {
        by_temp_id: (parsed.patients.iter())
            .map(|patient| (patient.temp_id.as_str(), patient))
            .collect(),
        row_ssns: (parsed.row_ssns.iter())
            .map(|row| ((row.sheet.as_str(), row.row_number), row.ssn.as_str()))
            .collect(),
        recorded,
        ids,
        names,
    };
    Ok(ResolvedPatients { rows, new, reused })
}

fn new_patient(patient: &ExcelPatient) -> Result<Patient, ExcelImportError> {
    Patient::new_with_temp_id(
        false,
        (!patient.name.is_empty()).then(|| patient.name.clone()),
        (!patient.ssn.is_empty()).then(|| patient.ssn.clone()),
        patient.temp_id.clone(),
    )
    .map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "Invalid patient in the workbook");
        ExcelImportError::PatientInvalid
    })
}

impl RowPatients<'_> {
    /// The id of the row's patient, or why the row has none.
    pub(super) fn patient_of(&self, row: &ExcelProcedure) -> Result<&str, SkipReason> {
        let temp_id = row.patient_temp_id.as_str();
        let patient = (self.by_temp_id.get(temp_id)).ok_or(SkipReason::PatientNotResolved)?;
        let targets = self.names.get(&name_key(&patient.name));
        let row_ssn = self
            .row_ssns
            .get(&(row.sheet_month.as_str(), row.source_row));
        match row_ssn {
            Some(_) if !patient.ssn.is_empty() => {
                (self.ids.get(temp_id).map(String::as_str)).ok_or(SkipReason::PatientNotResolved)
            }
            // EXI-082, EXI-083
            Some(ssn) => (self.recorded.by_ssn.get(ssn).copied())
                .or_else(|| targets?.by_unknown_ssn.as_deref())
                .ok_or_else(|| SkipReason::SsnNotOnRecord {
                    name: patient.name.clone(),
                }),
            // EXI-033
            None => {
                (targets.and_then(|t| t.by_name.as_deref())).ok_or_else(|| SkipReason::NameShared {
                    name: patient.name.clone(),
                })
            }
        }
    }
}

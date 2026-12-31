//! OS-agnostic USB HID report descriptor parser.

use std::collections::BTreeSet;

/// Direction / class of a HID report declared in a report descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HidReportKind {
    /// Device-to-host input report.
    Input,
    /// Host-to-device output report.
    Output,
    /// Bidirectional feature report.
    Feature,
}

/// One parsed item group from a raw USB HID report descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidReport {
    /// Report ID byte when numbered reports are used (`None` for unnumbered reports).
    pub report_id: Option<u8>,
    /// Active HID usage page at the point of the main item.
    pub usage_page: u16,
    /// Report kind (`Input`, `Output`, or `Feature`).
    pub kind: HidReportKind,
    /// Report item bit width (`report_size * report_count`).
    pub bit_len: u32,
    /// Report item byte width (`ceil(bit_len / 8)`).
    pub byte_len: u32,
}

/// Summary of report IDs and usage pages parsed from a HID report descriptor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HidReportSummary {
    /// Individual parsed report items in descriptor order.
    pub reports: Vec<HidReport>,
    /// Deduplicated, sorted usage pages referenced in the descriptor.
    pub usage_pages: Vec<u16>,
    /// Deduplicated, sorted input report IDs.
    pub input_report_ids: Vec<u8>,
    /// Deduplicated, sorted output report IDs.
    pub output_report_ids: Vec<u8>,
    /// Deduplicated, sorted feature report IDs.
    pub feature_report_ids: Vec<u8>,
}

impl HidReportSummary {
    /// Parse raw HID report descriptor bytes into a [`HidReportSummary`].
    #[must_use]
    pub fn from_descriptor(descriptor: &[u8]) -> Self {
        let reports = parse_hid_reports(descriptor);
        let mut usage_pages = BTreeSet::new();
        let mut input_ids = BTreeSet::new();
        let mut output_ids = BTreeSet::new();
        let mut feature_ids = BTreeSet::new();

        for report in &reports {
            if report.usage_page != 0 {
                usage_pages.insert(report.usage_page);
            }
            if let Some(id) = report.report_id {
                match report.kind {
                    HidReportKind::Input => {
                        input_ids.insert(id);
                    }
                    HidReportKind::Output => {
                        output_ids.insert(id);
                    }
                    HidReportKind::Feature => {
                        feature_ids.insert(id);
                    }
                }
            }
        }

        Self {
            reports,
            usage_pages: usage_pages.into_iter().collect(),
            input_report_ids: input_ids.into_iter().collect(),
            output_report_ids: output_ids.into_iter().collect(),
            feature_report_ids: feature_ids.into_iter().collect(),
        }
    }

    /// Returns `true` if the descriptor declares a report of `kind` with `report_id`.
    #[must_use]
    pub fn has_report(&self, kind: HidReportKind, report_id: u8) -> bool {
        let ids = match kind {
            HidReportKind::Input => &self.input_report_ids,
            HidReportKind::Output => &self.output_report_ids,
            HidReportKind::Feature => &self.feature_report_ids,
        };
        ids.binary_search(&report_id).is_ok()
    }

    /// Returns `true` if the descriptor declares every `(kind, report_id)` pair in `required`.
    #[must_use]
    pub fn has_all_reports(&self, required: &[(HidReportKind, u8)]) -> bool {
        required
            .iter()
            .all(|&(kind, report_id)| self.has_report(kind, report_id))
    }
}

/// Parse raw HID report descriptor bytes into individual [`HidReport`] entries.
#[must_use]
pub fn parse_hid_reports(descriptor: &[u8]) -> Vec<HidReport> {
    let mut reports = Vec::new();
    let mut offset = 0;
    let mut usage_page = 0_u16;
    let mut report_id = None;
    let mut report_size = 0_u32;
    let mut report_count = 0_u32;

    while offset < descriptor.len() {
        let prefix = descriptor[offset];
        offset += 1;
        if prefix == 0xfe {
            if offset + 1 >= descriptor.len() {
                break;
            }
            let data_len = usize::from(descriptor[offset]);
            offset = offset.saturating_add(2 + data_len);
            continue;
        }

        let size_code = prefix & 0x03;
        let data_len = match size_code {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        if offset + data_len > descriptor.len() {
            break;
        }
        let item_type = (prefix >> 2) & 0x03;
        let tag = (prefix >> 4) & 0x0f;
        let value = little_endian_value(&descriptor[offset..offset + data_len]);
        offset += data_len;

        match (item_type, tag) {
            (1, 0x0) => usage_page = u16::try_from(value).unwrap_or(u16::MAX),
            (1, 0x7) => report_size = value,
            (1, 0x8) => report_id = Some(u8::try_from(value).unwrap_or(u8::MAX)),
            (1, 0x9) => report_count = value,
            (0, 0x8) => reports.push(make_report(
                usage_page,
                report_id,
                HidReportKind::Input,
                report_size,
                report_count,
            )),
            (0, 0x9) => reports.push(make_report(
                usage_page,
                report_id,
                HidReportKind::Output,
                report_size,
                report_count,
            )),
            (0, 0x0b) => reports.push(make_report(
                usage_page,
                report_id,
                HidReportKind::Feature,
                report_size,
                report_count,
            )),
            _ => {}
        }
    }

    reports
}

const fn make_report(
    usage_page: u16,
    report_id: Option<u8>,
    kind: HidReportKind,
    report_size: u32,
    report_count: u32,
) -> HidReport {
    let bit_len = report_size.saturating_mul(report_count);
    HidReport {
        report_id,
        usage_page,
        kind,
        bit_len,
        byte_len: bit_len.div_ceil(8),
    }
}

fn little_endian_value(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .enumerate()
        .fold(0_u32, |value, (index, byte)| {
            value | (u32::from(*byte) << (index * 8))
        })
}

#[cfg(test)]
mod tests {
    use super::{HidReportKind, HidReportSummary, parse_hid_reports};

    #[test]
    fn parses_vendor_ff13_output_and_input_reports() {
        let descriptor = [
            0x06, 0x13, 0xff, // Usage Page (0xff13)
            0x75, 0x08, // Report Size (8)
            0x95, 0x02, // Report Count (2)
            0x85, 0x06, // Report ID (6)
            0x91, 0x02, // Output
            0x85, 0x07, // Report ID (7)
            0x81, 0x02, // Input
        ];

        let reports = parse_hid_reports(&descriptor);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].usage_page, 0xff13);
        assert_eq!(reports[0].report_id, Some(6));
        assert_eq!(reports[0].kind, HidReportKind::Output);
        assert_eq!(reports[0].bit_len, 16);
        assert_eq!(reports[0].byte_len, 2);

        assert_eq!(reports[1].usage_page, 0xff13);
        assert_eq!(reports[1].report_id, Some(7));
        assert_eq!(reports[1].kind, HidReportKind::Input);
        assert_eq!(reports[1].bit_len, 16);
        assert_eq!(reports[1].byte_len, 2);

        let summary = HidReportSummary::from_descriptor(&descriptor);
        assert_eq!(summary.usage_pages, vec![0xff13]);
        assert!(summary.has_all_reports(&[(HidReportKind::Output, 6), (HidReportKind::Input, 7),]));

        let without_input = &descriptor[..descriptor.len() - 4];
        let partial = HidReportSummary::from_descriptor(without_input);
        assert!(partial.has_report(HidReportKind::Output, 6));
        assert!(!partial.has_report(HidReportKind::Input, 7));
        assert!(
            !partial.has_all_reports(&[(HidReportKind::Output, 6), (HidReportKind::Input, 7),])
        );
    }

    #[test]
    fn parses_vendor_ff00_and_handles_edge_cases() {
        assert_eq!(parse_hid_reports(&[]), Vec::new());

        // Truncated long item (0xfe) stops cleanly without panicking.
        assert_eq!(parse_hid_reports(&[0xfe]), Vec::new());
        assert_eq!(parse_hid_reports(&[0xfe, 0x02]), Vec::new());

        // Valid long item skipped, unnumbered report with rounding and feature report on 0xff00,
        // followed by a truncated trailing item.
        let descriptor = [
            0xfe, 0x02, 0xaa, 0x11, 0x22, // Long item (len=2, tag=0xaa, 2 payload bytes)
            0x06, 0x00, 0xff, // Usage Page (0xff00)
            0x75, 0x03, // Report Size (3)
            0x95, 0x03, // Report Count (3) => 9 bits => 2 bytes
            0xb1, 0x02, // Feature (unnumbered)
            0x77, 0xff, 0xff, 0xff, 0xff, // Report Size (u32::MAX)
            0x95, 0x02, // Report Count (2) => saturates bit_len
            0x81, 0x02, // Input
            0x06, 0x13, // Truncated 2-byte Usage Page
        ];

        let reports = parse_hid_reports(&descriptor);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].report_id, None);
        assert_eq!(reports[0].usage_page, 0xff00);
        assert_eq!(reports[0].kind, HidReportKind::Feature);
        assert_eq!(reports[0].bit_len, 9);
        assert_eq!(reports[0].byte_len, 2);

        assert_eq!(reports[1].kind, HidReportKind::Input);
        assert_eq!(reports[1].bit_len, u32::MAX);
        assert_eq!(reports[1].byte_len, u32::MAX.div_ceil(8));

        let summary = HidReportSummary::from_descriptor(&descriptor);
        assert_eq!(summary.usage_pages, vec![0xff00]);
        assert_eq!(summary.input_report_ids, Vec::<u8>::new());
        assert_eq!(summary.feature_report_ids, Vec::<u8>::new());
    }
}

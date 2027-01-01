/** A fund as a field shows it: its identifier, then its name (#1272). */
export function formatFundLabel(fund: { fund_identifier: string; name: string }): string {
  return `${fund.fund_identifier} (${fund.name})`;
}

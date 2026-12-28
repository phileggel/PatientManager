# External services and embedded files

The terms of what the application calls and of what it embeds. `just licence-check` reads the
licence of every dependency the application ships; it sees neither a service nor a file copied
into the source. `/app:dep-audit` reads this document again before a release. It records what
the providers write, read on the date given; it is not legal advice.

## Services called

One: GitHub Releases. The application sends no other request; its data stays on the computer.

### GitHub Releases

- **Used for**: the in-app update. The application reads `releases/latest/download/latest.json`
  of this public repository, then downloads the installer it names.
- **Terms** (read 2026-12-22): the
  [Terms of Service](https://docs.github.com/en/site-policy/github-terms/github-terms-of-service)
  (effective 2026-04-27) and the
  [Acceptable Use Policies](https://docs.github.com/en/site-policy/acceptable-use-policies/github-acceptable-use-policies).
  - **Limits**: "There is no limit on the total size of a release, nor bandwidth usage"
    ([About releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)).
    Use "significantly excessive in relation to other users" may be throttled
    (Acceptable Use Policies, § 9).
- **Without it**: no in-app update; a release is installed by hand.
- **Decision**: keep.

## Embedded files

- **Liberation Sans** (regular, bold), in the fund payment report's PDF —
  `src-tauri/resources/fonts/`, OFL-1.1, its text beside the files. The licence allows a font to be
  bundled with software and embedded in a document. Keep.
- **The two sounds**, `src/ui/sound/` — made for this application: no third party's licence. Keep.
- **Roboto**, in the folder of Liberation Sans — Apache-2.0. Used by the test fixture writers only: not shipped.

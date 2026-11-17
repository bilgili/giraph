## ADDED Requirements

### Requirement: Data rows
Each language plugin SHALL say if it is a data row. One table in `gg-extract`, keyed by row name, SHALL list the data rows. The table SHALL hold `json`, `json5`, `yaml`, `toml`, `ini`, `csv`, `xml`, `properties`, `dotenv`, `markdown`, `rst`, `po`, `kdl`, `ron`, `requirements`, `gitignore`, `gitattributes`, `sshconfig`, `diff`, `bibtex`, `hyprlang`, and `kconfig`. Each name of the table SHALL be a row of the registry. The value SHALL NOT enter the engine fingerprint.

#### Scenario: JSON and Python
- **WHEN** a caller asks if the plugin of `a.json` and the plugin of `a.py` are data rows
- **THEN** the answer is yes for `a.json` and no for `a.py`

#### Scenario: Row with embedded code
- **WHEN** a caller asks if the plugin of `comp.vue` is a data row
- **THEN** the answer is no

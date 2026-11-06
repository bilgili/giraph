## MODIFIED Requirements

### Requirement: Embeddable nodes and embed text
The system SHALL embed only nodes of the kinds `Class`, `Function`, `Method`, and `Variable`. The system SHALL build the embed text from the template `"{kind} {qn}\n{sig}\n{body}"`. `{body}` SHALL be the lines `span[0]` to `span[1]` of the blob `<source sha>:<file>`, where the source sha is the one in the subject of the graph commit. The system SHALL read the blob from git and never from the working tree. The embedder SHALL truncate the text to the token limit. The embedder SHALL split the texts of one embed call into model calls, in ascending token count, and SHALL return the vectors in the order of the texts. A model call SHALL hold at most 8 texts and at most 2048 padded tokens, where the padded tokens of a model call are its text count times the token count of its longest text. A text over 2048 tokens SHALL run in a model call of its own. The estimated working memory of each model call SHALL be at or below the memory budget less the peak resident memory of the process after the model loads. The estimate SHALL count each text of a model call at the token count of the longest text of that model call. For a model with dynamic quantization, and for the precision `int8`, each text SHALL run in a model call of its own. A text whose own estimate is over the budget SHALL run in a model call of its own, and the embedder SHALL report the count of such texts on standard error. The memory budget and the bounds of a model call SHALL NOT change the embed text, the truncation, or `model_fp`, and SHALL NOT change a vector beyond floating-point rounding. The memory budget SHALL apply to each process on its own. The memory of one model call SHALL NOT depend on the number of nodes in the repository. With the default model in fp32, the design of the change `fix-embed-token-batching` measures under 1.5 GB per model call above the loaded model.

#### Scenario: Body comes from git
- **WHEN** `giraph embed` runs while the working tree holds an uncommitted edit of a function body
- **THEN** the embed text of that function uses the body of the committed blob

#### Scenario: Folder nodes get no vector
- **WHEN** `giraph embed` embeds a graph with `Folder`, `File`, and `Function` nodes
- **THEN** only the `Function` nodes get rows

#### Scenario: Long texts do not pad short texts
- **WHEN** one embed call holds 100 texts of 50 tokens and 2 texts of 2048 tokens
- **THEN** no model call holds both a text of 50 tokens and a text of 2048 tokens

#### Scenario: Budget bounds each model call
- **WHEN** the memory budget is 8 GiB, the process peak after the model loads is 3 GiB, and the texts of one embed call have mixed lengths
- **THEN** the estimated working memory of each model call with more than one text is at or below 5 GiB; the budget limits this estimate, not the measured peak

#### Scenario: Text over the budget
- **WHEN** the estimate of one text is over the memory budget
- **THEN** the embedder embeds that text alone and reports one text over the budget

#### Scenario: Long bodies do not multiply memory
- **WHEN** one embed call holds 1000 texts of 2048 tokens each
- **THEN** every model call holds one text, and the vectors come back in the order of the texts

#### Scenario: Short texts share a model call up to the text count
- **WHEN** one embed call holds 9 texts of 10 tokens and the memory budget is not the bound
- **THEN** one model call holds 8 texts and one model call holds 1 text

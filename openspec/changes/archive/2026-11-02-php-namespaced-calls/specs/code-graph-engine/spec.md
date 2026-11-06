## ADDED Requirements

### Requirement: PHP namespaced calls
For a PHP file, a function call whose function is a namespace path (`\App\Util\helper(..)`, `App\Util\helper(..)`, `namespace\foo(..)`) SHALL record its callee as the last name of the path, the same name a bare call `helper(..)` records, unless that name is a keyword of the row. A static call `Type::method(..)` SHALL record the callee `method`, except the `Route::` forms that keep their scope.

#### Scenario: Namespaced function call
- **WHEN** `src/a.php` contains `\App\Util\helper($s);` inside `function run($s)`
- **THEN** the delta has a USAGE edge from `run` with the callee text `helper`

#### Scenario: Relative name call
- **WHEN** a PHP function calls `namespace\foo()`
- **THEN** the delta has a USAGE edge with the callee text `foo`

#### Scenario: Global function through the root namespace
- **WHEN** a PHP function calls `\count($xs)`
- **THEN** the delta has a USAGE edge with the callee text `count`, and no edge with the callee text `\count`

#### Scenario: Static call keeps its last segment
- **WHEN** a PHP function calls `\App\Mem::make()` and `Route::get('/')`
- **THEN** the delta has USAGE edges with the callee texts `make` and `Route::get`

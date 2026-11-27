<div align="center">
  <img src="assets/obsx-logo.png" alt="Логотип obsx" width="144" />
  <h1>obsx</h1>
  <p><strong>Ваш Vault. Ваши правила. Любая среда.</strong></p>
</div>

`obsx` — Rust CLI для работы с Obsidian Vault без обязательного Electron. Один бинарь объединяет headless-доступ к файлам и APP-режим через [официальный Obsidian CLI](https://help.obsidian.md/cli). Интеграции с нейросетями находятся в [`integrations/ai`](integrations/ai); Kimi-плагин `obsidian-headless` — в подразделе [`kimi`](integrations/ai/kimi) и не дублирует роутер.

<div align="center">
  <img src="assets/obsx-version.png" alt="Команда obsx version с ASCII-логотипом" width="960" />
</div>

## Безопасность

- Точные пути от корня Vault; абсолютные selectors, `..`, symlink escape и доступ к `.obsidian`, `.obsx`, `.trash` отклоняются.
- Перезапись использует temp-файл в той же директории, `sync_all`, повторный fingerprint перед rename и чтение для verify-after-write.
- Fingerprint включает размер, mtime в наносекундах и SHA-256. Внешняя правка возвращает JSON `CONFLICT`, HTTP 409, exit 9; прежний файл не перезаписывается намеренно.
- `--expected-sha256` связывает запись с конкретной версией, прочитанной агентом.
- `--backup` сохраняет до 10 копий на заметку в `.obsx/backups`. Batch rename/tag rename включают backup принудительно.
- `note delete` в headless перемещает файл в `.obsx/trash`; в APP использует корзину Obsidian.
- Пакетные rename и tags rename запрещены при запущенном Obsidian. Сначала используйте `--dry-run`, затем явное `--yes`.

## Роутер

Роутер находится в `obsx`, а Kimi — тонкий адаптер.

| Ситуация | `auto` | `app` | `headless` |
|---|---|---|---|
| Obsidian закрыт, одиночная запись | HEADLESS | ошибка, приложение не запускается неявно | HEADLESS |
| Obsidian запущен, одиночная запись | официальный CLI | официальный CLI | ошибка защиты dirty buffer |
| Batch при запущенном Obsidian | ошибка | ошибка | ошибка |
| Read-only | прямое чтение | прямое чтение | прямое чтение |

Для APP требуется Obsidian 1.12.7+ и включённый **Settings → General → Command line interface**. Вызов ограничен 15 секундами. После APP-записи `obsx` проверяет файл повторным чтением. Если текущий процесс видит устаревший PATH, `obsx` дополнительно ищет `Obsidian.com` рядом с запущенным `Obsidian.exe`.

## Установка в Windows

Скачайте последний [Inno Setup-инсталлятор](https://github.com/Sagenza/obsx/releases/latest/download/obsx-windows-x86_64-setup.exe) и проверьте его по [`SHA256SUMS.txt`](https://github.com/Sagenza/obsx/releases/latest/download/SHA256SUMS.txt). Установка не требует прав администратора: бинарь размещается в `%LOCALAPPDATA%\Programs\obsx`, а каталог один раз добавляется в пользовательский `PATH`. Обновление выполняется поверх существующей установки, удаление — через параметры Windows, с очисткой только собственной записи в `PATH`.

После установки откройте новый терминал:

```bat
obsx version
obsx --json vaults list
```

Для нейросетей и автоматической установки подготовлены [`llms.txt`](llms.txt) и [подробная AI-инструкция](docs/AI_INSTALLATION.md) с проверкой SHA-256, интерактивным и явно запрошенным тихим режимом, выбором Vault и правилами безопасности.

### Автообновление через GitHub

На Windows x64 `obsx` обновляется из последнего стабильного GitHub Release. Перед установкой проверяются размер и SHA-256 установщика. Обновление завершается после выхода текущей команды; права администратора для стандартной пользовательской установки не нужны.

```bat
obsx update --check
obsx update
obsx --json update --check
```

`--check` только проверяет наличие новой версии и ничего не скачивает. Для приватного репозитория можно задать `GH_TOKEN` или `OBSX_GITHUB_TOKEN`; после публикации репозитория токен не нужен.

### Портативный ZIP и script-инсталлятор

Распакуйте `obsx-windows-x86_64.zip` и запустите `install.cmd` из командной строки:

```bat
install.cmd
install.cmd -Vault "D:\Media\Документы\Obsidian"
install.cmd -InstallDir "C:\Tools\obsx"
install.cmd -Uninstall
```

Script-инсталлятор не использует `setx` и не усекает существующий `PATH`. Повторная установка идемпотентна. Для sandbox-теста используется `-PathScope Process`; он не меняет пользовательское окружение.

После merge в `main` или `master` **release-please** создаёт или обновляет release PR. Merge этого PR создаёт тег и релиз, после чего CI прикрепляет все пакеты. Правила описаны в [docs/RELEASING.md](docs/RELEASING.md).

## Сборка

```bash
cargo build --release
cargo test
```

Бинарь: `target/release/obsx` (`obsx.exe` в Windows). Для постоянного использования можно выполнить `cargo install --path .`.

## Выбор Vault

```bash
obsx --json vaults list
obsx --json --vault "/path/to/Vault" vaults info
```

Если `--vault` не указан, используются `OBSX_VAULT`, ближайший родитель текущей директории с `.obsidian` или единственный известный Vault из `obsidian.json`.

## Команды

```text
obsx app status
obsx note read/create/append/edit/delete ...
obsx search "query" [--tag project] [--path folder] [--limit 100] [--case]
obsx links list [note.md]
obsx links backlinks note.md
obsx props get/set/remove ...
obsx tags list
obsx tags rename old new --dry-run
obsx daily today
obsx daily open YYYY-MM-DD
obsx template list
obsx template apply Template note.md [--title Title] [--yes]
obsx rename old.md --to new.md --dry-run
obsx bases query file.base [--view Name] [--limit 100]
obsx dataview query "TABLE status FROM \"Projects\" WHERE status = active LIMIT 20"
obsx watch [--debounce-ms 250]
obsx version
obsx update --check
obsx update
```

`--content -` читает содержимое из stdin. В аргументах `\n` и `\t` преобразуются в перевод строки и табуляцию.

### Примеры безопасной записи

```bash
obsx --json --vault "/path/to/Vault" note read "Projects/obsx.md"
obsx --json --vault "/path/to/Vault" --expected-sha256 "<sha256-from-read>" \
  note append "Projects/obsx.md" --content "New line"
obsx --json --vault "/path/to/Vault" --backup \
  note edit "Projects/obsx.md" --find "old" --replace "new" --all
```

## JSON и exit codes

Успех:

```json
{"ok":true,"schemaVersion":1,"command":"note.read","data":{},"route":null,"warnings":[]}
```

Ошибка:

```json
{"ok":false,"schemaVersion":1,"error":{"code":"CONFLICT","message":"...","httpStatus":409,"details":{}}}
```

| Exit | Значение |
|---|---|
| 0 | успех |
| 2 | разбор аргументов |
| 3 | объект не найден |
| 4 | неверный/небезопасный ввод |
| 5 | состояние Obsidian не допускает операцию |
| 6 | официальный CLI недоступен, ошибка или timeout |
| 7 | I/O или verification failure |
| 9 | optimistic concurrency conflict |
| 10 | неподдерживаемая конструкция |

## Community-плагины и запросы

Headless не исполняет JavaScript плагинов. Core Daily notes и Templates читаются из `.obsidian/*.json`. Поддерживаются `{{date}}`, `{{time}}`, `{{title}}`, в том числе `{{date:FORMAT}}` и `{{time:FORMAT}}`; форматы Moment переводятся для основных токенов.

Dataview — только read-only subset: `TABLE`, `LIST`, `FROM`, простые `WHERE` с `AND`, `SORT`, `LIMIT`. Поддерживаются свойства frontmatter, `file.name`, `file.path`, `file.folder`, `file.tags`, сравнения и `contains`. JavaScript и произвольные выражения отклоняются.

Bases — read-only subset YAML: группы `and`, `or`, `not` со строковыми сравнениями/`file.hasTag()`, первый `order`, `limit` выбранного view. Неизвестные верхнеуровневые поля возвращаются как warnings; неподдерживаемые фильтры дают явную ошибку.

`watch` выводит JSONL create/modify/remove/access с bounded queue 1024 и debounce, игнорирует служебные каталоги и завершается по Ctrl-C.

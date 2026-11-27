# obsx

`obsx` — Rust CLI для работы с Obsidian Vault без обязательного Electron. Один бинарь объединяет headless-доступ к файлам и APP-режим через [официальный Obsidian CLI](https://help.obsidian.md/cli). Kimi-плагин `obsidian-headless` находится в `plugins/personal/obsidian-headless` и не дублирует роутер.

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

Распакуйте `obsx-windows-x86_64.zip` и запустите `install.cmd` из командной строки:

```bat
install.cmd
install.cmd -Vault "D:\Media\Документы\Obsidian"
```

По умолчанию бинарь устанавливается в `%LOCALAPPDATA%\Programs\obsx\obsx.exe`. Каталог добавляется в пользовательский `PATH` без прав администратора и без использования `setx` (существующий PATH не усекается). Параметр `-Vault` дополнительно записывает `OBSX_VAULT`. После установки откройте новый терминал, чтобы он унаследовал обновлённый PATH.

Дополнительно:

```bat
install.cmd -InstallDir "C:\Tools\obsx"
install.cmd -Uninstall
```

`install.cmd -Uninstall` удаляет бинарь и свою запись из PATH. Повторная установка идемпотентна: дубли каталога в PATH не создаются. Для sandbox-теста используется `-PathScope Process`; он не меняет пользовательское окружение.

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
obsx sapp sync [--dry-run]
obsx sapp push [--dry-run]
obsx sapp pull [--dry-run]
obsx watch [--debounce-ms 250]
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

## SingularityApp (obsidian-sapp)

`obsx sapp` зеркалит протокол community-плагина `obsidian-sapp` и работает с тем же состоянием: `.obsidian/plugins/obsidian-sapp/data.json` (настройки и журнал синхронизации) и токеном `~/.singularity-token`.

- При запущенном Obsidian `sapp sync` делегирует команду плагину (`obsidian-sapp:sync-vault` / `sync-vault-dry` для `--dry-run`) через официальный CLI. В этом режиме `pull`, `push` и `pull --dry-run` не поддерживаются — у плагина нет таких команд, используйте его интерфейс.
- При закрытом Obsidian выполняется нативный headless-синхронизатор: разбор строк `#sapp`, FNV-1a по UTF-16, projectMap, метка 🆔 и журнал — по той же семантике, что у плагина. Журнал пишется атомарно с `--expected-sha256` и backup.
- `sync` — двусторонняя синхронизация (pull изменений и push новых/изменённых строк). `push` — только отправка в SingularityApp. `pull` — только получение статусов. `--dry-run` показывает план без записи в API, файлы и журнал.

Требуется `obsidian-sapp` установленным и настроенным в Vault (projectMap, даты). Headless-режим — единственный способ прогнать синхронизацию без GUI Obsidian.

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

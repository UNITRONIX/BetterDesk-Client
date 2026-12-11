# Oficjalny klient BetterDesk (desktop)

Ten fork ([BetterDesk-Client](../)) jest **oficjalnym klientem desktop BetterDesk**:

1. **Nie łączy się** z publiczną infrastrukturą rustdesk.com.
2. Użytkownik **wpisuje** ID / Relay / API / Key (Settings → Network) lub importuje deploy string z panelu.
3. Klient **identyfikuje się** wobec API jako `betterdesk-desktop` (`device_type` / `client_product`) oraz jawnym `product_sku` (`betterdesk-desktop` | `betterdesk-support`).
4. Mechanizmy konfiguracji (`BETTERDESK_SUPPORT_CONFIG_B64`, deploy string i legacy `custom.txt`) są zachowane pod **Client Generator** w panelu web (dwa SKU — dualizm poniżej).

## Kill public cloud

| Warstwa | Zachowanie |
|---------|------------|
| `RENDEZVOUS_SERVERS` | puste — brak `rs-ny.rustdesk.com` |
| `get_api_server_` | pusty string zamiast `admin.rustdesk.com` |
| `get_key` | brak fallbacku do publicznego `RS_PUB_KEY` |
| Update check | URL pusty — nie woła `api.rustdesk.com` |
| Connect `id@public` | zablokowane / ignorowane |

Bez skonfigurowanego serwera klient **nie rejestruje się** na publicznym cloudu. Status bar pokazuje tip → otwiera Settings → Network.

## Ręczna konfiguracja (produkt codzienny)

1. Panel BetterDesk → Dashboard → **RustDesk Client Configuration**.
2. W kliencie: Settings → Network → ID / Relay / API / Key (lub **Import** deploy string).
3. API: `http://<host>:21114` (native) lub `:21121` (Docker AIO); klucz = `id_ed25519.pub`.

Deploy string = `reverse(base64({host,relay,api,key}))` — ten sam format co stock RustDesk / Dashboard.

## Identyfikacja klienta

`get_sysinfo()`, heartbeat i enrollment wysyłają m.in.:

- `app_name` — `BetterDesk Client` / `BetterDesk Support Agent` (lub z `custom.txt`)
- exe / proces — `betterdesk` (`betterdesk.exe` na Windows)
- `client` / `client_product` / `device_type` — zawsze `betterdesk-desktop` (`BETTERDESK_CLIENT_PRODUCT`; legacy CDAP-safe)
- `product_sku` — `betterdesk-desktop` (full) or `betterdesk-support` (bake-in incoming-only)
- `conn_mode` — `normal` or `incoming-only` (effective mode; permanent Support
  Agent comes from `HARD_SETTINGS`; full client may carry a signed API policy)
- `effective_conn_mode`, `policy_revision`, `policy_status` — remote policy state
  for clients with capability `connection-mode.remote-control`
- opcjonalnie `enrollment_status`, `branding_revision`, `branding_source`
- `license` — `AGPL-3.0-only`
- `upstream_project` / `upstream_repo` — RustDesk + `https://github.com/rustdesk/rustdesk`
- `source_repo` — `https://github.com/UNITRONIX/BetterDesk-Client`

Helper HTTP: [`src/hbbs_http/betterdesk.rs`](../src/hbbs_http/betterdesk.rs) (`/api/health`, `/api/branding`, `/api/server-key`, identity helpers).

## Dualizm SKU (Full Client vs Support Agent)

The panel Generator builds **two** product variants from the same source. The
full client stays configurable; Support embeds the server profile at build time
and does not use `custom.txt`. The full client may separately enable reversible
effective-mode control via API; that does not change SKU and does not weaken
the permanent Support Agent.

| SKU | Generator / bake-in | Desktop mode | Servers / key | Branding | Strategy / API config |
|-----|---------------------|--------------|-----------------|----------|------------------------|
| **BetterDesk Client** (full) | Official Desktop (default `remote-connection-mode=Y`) or `examples/betterdesk-custom.example.json` | Normal by default; remotely `incoming-only` (hybrid) | `default-settings` or fleet `override-settings` | `GET /api/branding` | Heartbeat `strategy` + enrollment + sysinfo + signed mode command |
| **BetterDesk Support Agent** | `product_type: betterdesk-support` / embedded Support workflow | **Permanent** `conn-type: incoming` | Baked into the signed payload + `hide-server-settings` | Same `/api/branding` | Branding + enrollment/status; **no** exit from incoming-only |

**Enforcement (panel / API — outside this repo):**

- On register/heartbeat: if `product_sku=betterdesk-support` (or tags `betterdesk-support,incoming-only`), mark the device as Support Agent.
- Do not send strategies that remove incoming-only or conflict with Support fleet servers.
- Panel UI may offer mode switching only for devices with capability
  `connection-mode.remote-control`; device details show `product_sku`,
  `conn_mode`, `policy_revision`, enrollment, and branding revision.

**Enforcement (client):** permanent Support Agent `conn-type` stays only in
`HARD_SETTINGS`; effective-mode commands are accepted only inside a
`betterdesk_envelope`, with server signature, device target, revision, and
expiry. Heartbeat `strategy` must not change mode or bypass the trusted
command.

## Client Branding (runtime, z API)

Po poprawnej konfiguracji Network (`api-server`) oficjalny klient **automatycznie** pobiera branding z publicznego `GET {api}/api/branding` (bez loginu konta, bez specjalnych uprawnień).

| Zachowanie | Szczegóły |
|------------|-----------|
| Trigger | pętla `hbbs_http::sync` (po heartbeat / gdy API skonfigurowane) |
| Persist | LocalConfig `branding-*` + plik logo; `branding-source=server` |
| Clear | gdy usunięto/zmieniono `api-server`, albo serwer ma `revision=0` (nigdy nie zapisano w panelu) |
| UI | Settings → Branding w trybie managed (read-only) gdy `branding-source=server` |
| Stock RustDesk | **nie** woła `/api/branding`; dostaje tylko bezpieczny podzbiór przez heartbeat `strategy.config_options` (np. `display-name`) |

Źródło prawdy edytuje panel: **Main → Client Branding** (nie Settings → Branding konsoli). Kontrakt: `schema_version`, `revision`, pola firmy/kontaktu/logo, `accent_color` i `background_color` (`#RRGGBB` lub `#AARRGGBB`), `profiles.betterdesk` / `profiles.rustdesk`.

## Attribution / licencja (AGPL-3.0)

BetterDesk Client **jest forkiem klienta RustDesk**. W Settings → About oraz w sysinfo:

- licencja **AGPL-3.0** (plik `LICENSE` w repo)
- link do **kodu źródłowego forka** (`BetterDesk-Client`)
- link do **upstream** (`rustdesk/rustdesk`)
- copyright UNITRONIX + oryginalnych autorów RustDesk / Purslane

Stałe: `UPSTREAM_*` / `FORK_REPO_URL` / `LICENSE_*` w [`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs) oraz [`flutter/lib/consts.dart`](../flutter/lib/consts.dart).

## Embedded build pod Generator (panel)

| Mechanizm | Rola |
|-----------|------|
| **Compile-time Support config** | Signed base64(NaCl-sign(JSON)) przekazany przez `BETTERDESK_SUPPORT_CONFIG_B64`; payload trafia do binarium |
| **Plain/signed `custom.txt`** | Legacy/migration only; nie jest wynikiem embedded production builda |
| **MSI template** | [`res/msi/preprocess.py`](../res/msi/preprocess.py) — cab2 z `custom.txt` + branding |
| **Deploy string** | Dashboard / Import — bez przebudowy binarki |
| **Exe license** | `host=`,`key=`,`api=`,`relay=` w nazwie pliku (portable) |

### Generowanie kluczy podpisujących

```bash
python scripts/new_custom_client_signing_pair.py
python scripts/verify_signing_key_pair.py --seed <plik-seeda>
python scripts/sign_custom_client_config.py examples/betterdesk-custom.example.json --seed <plik-seeda> > custom.txt
```

Skrypt zapisuje **publiczny** klucz do `res/betterdesk/` (do commita) i **prywatny** seed
poza drzewem repo (`%LOCALAPPDATA%\BetterDesk\QS-signing\` na Windows). Seed nigdy nie
wchodzi do gita — `*.seed` jest ignorowany. Wcześniejszy `custom-client-signing.seed.example`
został usunięty: trafił na produkcyjną konsolę, więc klucz wymieniono.

Po wygenerowaniu przebuduj klienta, żeby `include_str!` wkompilował nowy `.pub`, i wgraj
seed na konsolę (`BETTERDESK_CUSTOM_CLIENT_SIGNING_SEED` lub `<dataDir>/custom-client-signing.seed`).
Przed zaufaniem konsoli sprawdź parę skryptem `verify_signing_key_pair.py` — niezgodny seed
daje profile, które klient po cichu odrzuca.

### Przykład `default-settings` (user może zmienić Network)

```json
{
  "app-name": "BetterDesk Client",
  "default-settings": {
    "custom-rendezvous-server": "desk.example.com",
    "relay-server": "desk.example.com",
    "api-server": "http://desk.example.com:21114",
    "key": "<id_ed25519.pub contents>"
  }
}
```

Fleet lock: te same pola w `override-settings` (+ opcjonalnie `hide-server-settings`).

## Support Agent (incoming-only, jak QuickSupport)

### QuickSupport z profilem Twojej instancji

Skopiuj [przykład profilu](../examples/betterdesk-support-agent.example.json) do własnego pliku JSON. Wpisz w polu `agent-name` na przykład `IT Support`, aby agent miał nazwę `BetterDesk - IT Support`. Puste pole daje nazwę `BetterDesk`. W skonfigurowanym instalatorze Windows ta nazwa pojawia się też w domyślnym katalogu w `Program Files`, skrótach i na liście aplikacji. Używaj liter ASCII, cyfr, spacji, łączników i podkreśleń. Uzupełnij publiczne adresy ID, relay i HTTPS API oraz klucz publiczny z `id_ed25519.pub`.

Do lokalnego buildu Windows x64 potrzebujesz narzędzi z [instrukcji buildu Windows](BUILD_DESKTOP.md) i wygenerowanego Flutter bridge. Skrypt domyślnie czyta ustawienia z `%ProgramData%\BetterDesk\build.env`.

```cmd
python -m pip install PyNaCl -r libs/portable/requirements.txt
python scripts/build_windows_qs.py "%USERPROFILE%\betterdesk-qs.json" --validate-only
python scripts/build_windows_qs.py "%USERPROFILE%\betterdesk-qs.json"
```

Skrypt tworzy parę kluczy podpisujących profil w `%LOCALAPPDATA%\BetterDesk\QS-signing` przy pierwszym użyciu i korzysta z niej przy kolejnych buildach. Skopiuj oba EXE z katalogu `target/qs-windows-*` na VM. Do udostępnienia ich przez portal użyj tych samych nazw plików i katalogu `BETTERDESK_PORTAL_WINDOWS_QS_DIR`.

#### Build w GitHub Actions

Workflow [BetterDesk embedded Support build](../.github/workflows/support-build.yml) przyjmuje podpisany profil oparty na [przykładzie Support Agent](../examples/betterdesk-support-agent.example.json). Profil zawiera publiczne adresy serwera ID, relay i API oraz klucz publiczny rendezvous. Ustaw klucz publiczny podpisujący profil w zmiennej repozytorium `BETTERDESK_EMBEDDED_SUPPORT_SIGNING_PUBLIC_KEY`. Bez tej zmiennej workflow korzysta z klucza `res/betterdesk/custom-client-signing.pub`.

Do testu pobierz artefakt `betterdesk-support-configured-windows-<generation_id>`. Aby panel mógł zaimportować wydanie, podaj `release_tag` w formacie `support-qs-vX.Y.Z`, dodaj `approve-mode=both`, `verification-method=use-both-passwords`, `allow-quick-support-password=Y` i `allow-logon-screen-password=N` w `override-settings` przed podpisaniem profilu oraz ustaw osobny sekret `BETTERDESK_SUPPORT_RELEASE_SIGNING_SEED`. W obu wariantach EXE agent czyta profil z własnego binarium. Rejestracja urządzeń działa zgodnie z polityką serwera.

Artefakt `betterdesk-support-<generation_id>` zawiera również paczki z tym samym podpisanym profilem dla Linuksa i macOS w wersjach x86_64 i ARM64.

- **Linux** Instalator `.deb` działa na Debianie i Ubuntu. Po rozpakowaniu archiwum portable uruchom `./root/usr/share/rustdesk/betterdesk` w rozpakowanym katalogu z bibliotekami i danymi.
- **macOS** Z obrazu `.dmg` przeciągnij aplikację do `Applications`. Wersja portable to pakiet `.app` w archiwum `.tar.gz`. Workflow preferuje notaryzowany `.dmg`, gdy build ma dostęp do danych podpisywania Apple.

### Wydanie Support Agent po merge do mastera

Pakiety buduje repozytorium `BetterDesk-Client`. Repozytorium `BetterDesk` dostarcza konsolę i portal, które weryfikują i udostępniają gotowe paczki.

#### Wydanie ogólne dla Windows, Linuksa i macOS

1. W repozytorium `BetterDesk-Client` otwórz **Actions → BetterDesk Support Agent generic release → Run workflow**. Wybierz `master`. W polu `source_ref` podaj SHA commita po merge’u, a `publish_release` ustaw na `false`. [Ręczne uruchamianie workflow](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow)
2. W podsumowaniu zakończonego przebiegu pobierz z **Artifacts** paczkę `betterdesk-support-generic-*`. Zawiera ona `manifest.json`, `manifest.sig`, `SHA256SUMS` i pliki do pobrania. Dla każdej architektury x64 i ARM64 oczekuj Windows Portable EXE oraz Installer EXE, Linuksa `.deb` oraz portable `.tar.gz` i macOS `.dmg` oraz aplikacji `.app` w archiwum `.tar.gz`. Windows może mieć dodatkowo ZIP i MSI. [Pobieranie artefaktów](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts)
3. Na czystych maszynach sprawdź start portable, instalację i odinstalowanie, ponowny start po restarcie i rzeczywistą sesję zdalną. Użyj adresu TEST i sparuj agentów ogólnych. Na Windows sprawdź oba EXE, na Debianie lub Ubuntu `.deb` i archiwum, a na macOS zarówno `.dmg`, jak i aplikację z archiwum. Potwierdź obsługę ARM64 na sprzęcie ARM64.
4. Po udanym teście utwórz nowy tag `support-vX.Y.Z` na **tym samym przetestowanym commicie** i wypchnij tylko ten tag. Push taga automatycznie uruchomi build i publikację w GitHub Releases. Wybierz numer wyższy od istniejącego wydania w repozytorium. Konsola wybiera najnowsze opublikowane wydanie o pasującym prefiksie.
5. W konsoli **TEST** wybierz **BetterDesk Agents → Import latest release**. Otwórz `/portal`, sprawdź zakładki **Portable** i **Installers** oraz pobierz próbkę każdej paczki. Po zatwierdzeniu testu wykonaj osobny import w odpowiedniej konsoli.

W kroku 4 możesz wypchnąć tag z PowerShella w repozytorium `BetterDesk-Client`.

```powershell
git fetch origin master
$sha = Read-Host "SHA przetestowanego commita"
$tag = Read-Host "Nowy tag w formacie support-vX.Y.Z"
git tag $tag $sha
if ($LASTEXITCODE -eq 0) { git push origin "refs/tags/$tag" }
```

Workflow potrzebuje sekretu repozytorium `BETTERDESK_SUPPORT_RELEASE_SIGNING_SEED`. Gdy używasz własnego klucza wydania, jego klucz publiczny trafia do `BETTERDESK_SUPPORT_RELEASE_PUBLIC_KEY` w konsoli, a repozytorium wydania do `BETTERDESK_SUPPORT_RELEASE_REPO`, np. `UNITRONIX/BetterDesk-Client`. Domyślny tryb importu pobiera publicznie dostępne wydania `support-v*`. Do testu samego buildu wystarczy artefakt z kroku 2.

Podpis manifestu służy do weryfikacji importu. Do podpisu EXE w Windows workflow korzysta z sekretów `SIGN_BASE_URL` i `SIGN_SECRET_KEY`. Notaryzacja macOS korzysta z `MACOS_P12_BASE64`, `MACOS_P12_PASSWORD`, `MACOS_CODESIGN_IDENTITY` i `MACOS_NOTARIZE_JSON`. Przed publikacją dla użytkowników sprawdź podpis EXE oraz notaryzację pobranego DMG.

#### QuickSupport z nazwą i adresem konkretnej instancji

1. Przygotuj osobny profil dla TEST z `agent-name`, adresami i publicznym kluczem tej instancji. Podpisz go skryptem `scripts/sign_custom_client_config.py` z opcją `--seed` wskazującą prywatny plik podpisujący profil. Publiczną część tej pary wpisz w zmiennej repozytorium `BETTERDESK_EMBEDDED_SUPPORT_SIGNING_PUBLIC_KEY`. W GitHub Actions wklej wyłącznie podpisany wynik Base64 jako `config_b64`.
2. Uruchom **Actions → BetterDesk embedded Support build → Run workflow** z `master`. Ustaw `client_commit` na SHA po merge’u, `generation_id` na identyfikator testu, np. `oci-test-1`, i zostaw `release_tag` puste.
3. Pobierz cztery samodzielne EXE Windows z `betterdesk-support-configured-windows-<generation_id>`. Instalatory i paczki portable Linuksa oraz macOS są w `betterdesk-support-<generation_id>`. Sprawdź, czy paczka łączy się z właściwą instancją bez wpisywania adresu. Na Windows potwierdź też nazwę w Program Files i skrótach, hasło jednorazowe i zapis hasła stałego, jeżeli profil je włącza.
4. Jeśli chcesz importować skonfigurowane **Windows EXE** przez panel, opublikuj je przez ten sam workflow z `release_tag=support-qs-vX.Y.Z` i `client_commit` identycznym z SHA przebiegu. Na tej konsoli ustaw `BETTERDESK_SUPPORT_RELEASE_KIND=configured-windows`, repozytorium i publiczny klucz wydania. Ten tryb importuje Windows EXE. Skonfigurowane paczki Linuksa i macOS pobiera się obecnie z **Artifacts**.

Support Agent to **osobny SKU** Generatora (patrz dualizm powyżej): użytkownik widzi **ID + hasło**, **nie łączy się** do innych urządzeń, a technik łączy się z **pełnego** BetterDesk desktop **do** agenta. Zdalny pulpit (input) jest jednokierunkowy (controller → host); chat / schowek / pliki mogą działać w obie strony wg uprawnień sesji.

Nie wymaga nowego protokołu — hard setting `conn-type: incoming` (`is_incoming_only()` w [`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs); blokada outbound w [`src/client.rs`](../src/client.rs); UI w [`flutter/lib/desktop/pages/desktop_home_page.dart`](../flutter/lib/desktop/pages/desktop_home_page.dart)).

### Embedded Support SKU

1. Zbuduj desktop jak w [BUILD_DESKTOP.md](BUILD_DESKTOP.md) albo użyj release `desktop/*` z GitHub Actions.
2. Dla lokalnego testu ustaw podpisany payload w `BETTERDESK_SUPPORT_CONFIG_B64` i zbuduj klienta.
3. Produkcyjna ścieżka to **panel BetterDesk → Generator** oraz workflow [`support-build.yml`](../.github/workflows/support-build.yml), który buduje sześć targetów i publikuje artefakt workflow bez `custom.txt`.

Top-level (→ `HARD_SETTINGS`):

| Klucz | Wartość | Efekt |
|-------|---------|--------|
| `conn-type` | `incoming` | Ukrywa Connect UI; blokuje outbound (wyjątek: verified switch-sides); `product_sku=betterdesk-support` |
| `disable-settings` | `Y` | Ukrywa Settings (opcjonalny lockdown floty) |

W `override-settings`: serwery + `key`, `hide-server-settings`, `hide-help-cards`.

### Runtime branding + enrollment

Z bake-in `api-server` (oba SKU):

- Branding: `GET /api/branding` (~60 s) — panel **Main → Client Branding**
- Enrollment: `POST /api/devices/register` z `device_type=betterdesk-desktop` (legacy) + `product_sku` / `conn_mode` / `tags` (managed → kolejka akceptacji; open → od razu)

Dla QS i instalatora przypisanego do instancji profil Generatora zawiera `betterdesk-instance-enrollment: Y`, adres API HTTPS i publiczny klucz serwera. Ustaw tryb rejestracji `managed`, aby operator zatwierdzał nowe urządzenia. Agent podpisuje zgłoszenie lokalnym kluczem instalacji, a serwer sprawdza powiązanie podpisu z własną instancją. Po akceptacji agent weryfikuje podpis serwera i zapisuje indywidualny token powiązany z adresem API, kluczem serwera i tożsamością urządzenia. Ta ścieżka wymaga aktualizacji serwera i wygenerowania nowych paczek z aktualnym klientem. Paczki ogólne pobierane z wydania wymagają osobnej konfiguracji instancji.

### CI: unified Full Client + Support Agent

Jedyny publiczny workflow release: [`.github/workflows/betterdesk-desktop-release.yml`](../.github/workflows/betterdesk-desktop-release.yml) (wołany build: [`flutter-build.yml`](../.github/workflows/flutter-build.yml) — **dwa warianty**: Full + generic Support).

| Trigger | Zachowanie |
|---------|------------|
| Push na `master` / `main` | Build obu SKU + **stable** release `v<ver>` (+ companion `support-v<ver>` dla panelu) |
| Push na `dev` | Build obu SKU + **development prerelease** `v<ver>-dev.<run>-<sha>` |
| Tag `v*` (lub legacy `desktop/*`) | Build + release pod tym tagiem |
| `workflow_dispatch` | Ręczny build / tag |

Jeden GitHub Release zawiera:
- pełny BetterDesk Client (`product_sku=betterdesk-desktop`, bez `custom.txt`)
- generic Support Agent (`product_sku=betterdesk-support`, incoming-only, bez bake-in serwera)
- opis z **dwoma tabelami** download (Full, potem Incoming-only)

Companion tag `support-v*` (te same assety Support + signed manifest) służy panelowi **BetterDesk Agents → Import latest release**. Osobny `betterdesk-support-generic-release.yml` jest deprecated. Embedded Support per klient nadal buduje `support-build.yml` (panel).

Zakres platform: **Windows / Linux / macOS** (x86_64 + aarch64; macOS arm64 może być pominięty gdy brak runnera). Brak jobów Android, iOS, AppImage, Flatpak, Sciter, DRM, web, F-Droid, nightly/tag upstream.

| Asset | Zawartość |
|-------|-----------|
| `betterdesk-*-windows-*.tar.gz` / `.exe` / `.msi` | Full Client: portable + instalatory Windows |
| `betterdesk-*-linux-*.deb` / `.rpm` / `*-portable.tar.gz` | Full Client: instalatory + portable Linux |
| `betterdesk-*-macos-*.dmg` / `.tar.gz` | Full Client: DMG + archiwum macOS |
| `betterdesk-support-generic-{windows\|linux\|macos}-*` | Support Agent: ZIP/EXE/MSI / portable tar |
| `generator-templates-*.tar.gz` + manifest | Czyste binaria pod konsolowy Generator |
| `betterdesk-template-*.msi` | MSI template (cab2) |

Pack lokalnie: `python scripts/pack_generator_templates.py --dist-root ./dist --out ./generator-templates --version … --archive`.
Walidacja: `python scripts/validate_generator_templates.py --root ./generator-templates`.
Manifest generatora wymaga kompletu Windows/Linux/macOS x86_64+aarch64, binariów bez `custom.txt`, markerów injectowania i hashy archiwów. Paczka zawiera także plik `.sha256` dla archiwum generatora.

### Baseline bezpieczeństwa floty

- Produkcja embedded: podpisany payload wkompilowany do binarium; seed tylko na konsoli (`BETTERDESK_CUSTOM_CLIENT_SIGNING_SEED`).
- Release klienta odrzuca unsigned plain JSON; plain JSON pozostaje dostępny wyłącznie dla buildów debug.
- Serwery w `override-settings` + `hide-server-settings` / `disable-settings`.
- Preferuj HTTPS dla `api-server` gdy panel to umożliwia; `/api/branding` jest publicznym GET (kosmetyka — zaufanie = Twój API).
- Technik używa pełnego klienta (bez `conn-type: incoming`).
- Support bundle może opcjonalnie dołączyć skrypty instalacji usługi/autostartu dla Windows, Linux i macOS. Opcje są wyłączone domyślnie.
- Branding firmy, kolorów i logo jest pobierany runtime przez `GET /api/branding`; obraz logo nie jest osadzany w `custom.txt` ani w paczce generatora.

### vs legacy CDAP Support Agent

Dawny Go/Wails Support Agent w monorepo BetterDesk został usunięty. Oficjalna ścieżka to **BetterDesk-Client** + embedded Support workflow + Generator w panelu (`product_type: betterdesk-support`).

## Pliki kluczowe

| Temat | Ścieżka |
|-------|--------|
| Defaults / kill public | `libs/hbb_common/src/config.rs` |
| API / key / custom.txt | `src/common.rs` |
| BetterDesk HTTP (branding + enrollment) | `src/hbbs_http/betterdesk.rs` |
| Signing keys | `res/betterdesk/` |
| Scripts | `scripts/generate_custom_client_signing_key.py`, `sign_custom_client_config.py`, `pack_generator_templates.py` |
| Przykład full client | `examples/betterdesk-custom.example.json` |
| Przykład Support Agent | `examples/betterdesk-support-agent.example.json` |
| Clean desktop CI | `.github/workflows/betterdesk-desktop-release.yml` |
| Łączność | [CONNECTIVITY.md](CONNECTIVITY.md) |

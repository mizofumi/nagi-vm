# Nagi WM (凪)

**壁紙と右上の透過インジケータだけ。静かで省電力な Linux Wayland ウィンドウマネージャ & デスクトップシェル。**  
*An ultra-minimal, battery-conscious Wayland compositor and desktop shell written in Rust.*

![Nagi WM Desktop & Right-Click Menu](./assets/screenshots/desktop-menu.png)

![Nagi WM Native Settings & Live Theme Editor](./assets/screenshots/theme-editor.png)

---

## コンセプト (Philosophy)

**Nagi (凪)** は「デスクトップには何もなく、必要なときにだけ右クリックと右上インジケータで全てが完結する」ことを目指してゼロから設計された Rust / Smithay 製の Wayland コンポジタです。

- **極限まで静かなデスクトップ**: アイコンもドックも画面横断パネルもありません。壁紙と、画面右上に浮かぶコンパクトな透過インジケータピルだけが表示されます。
- **右上透過インジケータ**: 現在日時・バッテリー・音量・画面輝度・WiFi・Bluetooth・バックグラウンド（最小化 / StatusNotifier 常駐）アプリを右上端に集約。音量・輝度の上でマウスホイールを回すだけで即調整、クリックでミニポップアップが開きます。
- **壁紙上の右クリックメニュー**:
  - **クイックランチャー**（指定したお気に入りアプリを最上部に配置）
  - **アプリケーション一覧**（アイコン＋日本語アプリ名・ホイールスクロール対応）
  - **ターミナル / ブラウザ** ワンクリック起動
  - **WiFi / Bluetooth** オンオフ＆クイック接続
  - **壁紙変更**（検出画像・省メモリグラデーション・最省電力単色）
  - **テーマ切替 & テーマエディタ**
  - **本体設定**
  - **ログアウト / ロック / 再起動 / シャットダウン**
- **ライブ・テーマエディタ内蔵 (`nagi-settings`)**: 6種類の組み込み和風/モダンテーマ（凪・墨OLED・抹茶・夜桜・氷Nord・和紙Light）に加え、GUIのカラー/透過度スライダーとライブプレビューで自分だけのテーマを作成し、WM再起動なしで即座に反映・TOML保存できます。
- **バッテリー最優先の省リソース駆動**:
  - **アイドル時 0 FPS (完全イベント駆動)**: 60fpsの常時再描画ループを持たず、`epoll` 上で完全スリープ。クライアントの描画更新・入力・分単位の時計更新が起きた瞬間のみ起床します。
  - **ダメージトラッキング描画**: `OutputDamageTracker` とキャッシュ済みテクスチャにより、変化した矩形領域のみを合成します。
  - **ゼロフォーク `sysfs` 読取**: バッテリー残量・消費電力(W)・バックライト輝度は `/sys/class/*` を直接読み取り、外部プロセス生成コストを排除。`nagi-settings` も常駐せず設定時のみ起動（`tiny-skia` ソフトウェア描画でGPUメモリ消費最小）します。

---

## アーキテクチャ (Architecture)

```mermaid
flowchart TD
    subgraph Workspace["nagi-wm Cargo Workspace"]
        Core["nagi-core<br/>Config / Theme TOML / XDG .desktop & Icon Scanner / Layout / IPC"]
        Sys["nagi-system<br/>Zero-fork sysfs Power & Backlight / PipeWire / NM WiFi / BlueZ / SNI Tray"]
        Shell["nagi-shell<br/>tiny-skia + cosmic-text + resvg Software UI Canvas<br/>(Wallpaper, Top-Right Pill, Popovers, Right-Click Menu, Titlebars)"]
        WM["nagi-wm & nagi-ctl<br/>Smithay Wayland Compositor (DRM/KMS/libseat + Nested Winit + XWayland)"]
        Settings["nagi-settings<br/>Lightweight iced + tiny-skia Native Settings & Live Theme Editor"]
    end

    WM --> Shell
    WM --> Sys
    WM --> Core
    Shell --> Core
    Shell --> Sys
    Sys --> Core
    Settings --> Core
    Settings --> Sys
    Settings -. "Unix Socket IPC ($XDG_RUNTIME_DIR/nagi-wm.sock)" .-> WM
```

| クレート | 役割 |
|---|---|
| `crates/nagi-core` | 設定スキーマ (`~/.config/nagi/config.toml`)、テーマ定義 (`Theme`)、XDG `.desktop` / アイコン探索、スナップ・レイアウト計算、UnixドメインソケットIPCプロトコル |
| `crates/nagi-system` | `sysfs` バッテリー＆消費電力(W) / バックライト (`systemd-logind` D-Bus フォールバック付)、`wpctl`/`pactl` 音量、`nmcli` WiFi、`bluetoothctl`、`org.kde.StatusNotifierWatcher` 常駐トレイ |
| `crates/nagi-shell` | `tiny-skia` + `cosmic-text` + `resvg` による高品質ベクター＆日本語テキスト描画（壁紙、右上インジケータ、ミニポップアップ、右クリックメニュー、極細タイトルバー） |
| `crates/nagi-wm` | Waylandコンポジタ本体 (`nagi-wm`) および CLI コントローラ (`nagi-ctl`)。TTY/DRM/GBM/libseat 直駆動 (`--tty`) と既存環境内プレビュー (`--winit`)・XWayland に対応 |
| `crates/nagi-settings` | 本体設定・クイックランチャー管理・WiFi/BT接続・壁紙選択・ライブテーマエディタを統合した軽量ネイティブGUI (`nagi-settings`) |

---

## インストールとパッケージビルド (Installation & Packaging)

### 1. Ubuntu / Debian (`.deb` パッケージ)

GitHub Releases の `.deb` をインストールするか、リポジトリから1コマンドで `.deb` を生成できます:

```bash
# ビルド依存パッケージの導入 (Ubuntu 24.04 / 26.04+)
sudo apt-get install -y rustc cargo pkg-config \
  libwayland-dev libgbm-dev libegl-dev libgles-dev \
  libinput-dev libudev-dev libseat-dev libdisplay-info-dev libxkbcommon-dev libfontconfig-dev

# .deb パッケージのビルド
make deb

# インストール (SDDM / GDM のセッション一覧に「Nagi WM (凪)」が登録されます)
sudo apt install ./dist/nagi-wm_0.1.0_amd64.deb
```

### 2. Arch Linux (`PKGBUILD`)

```bash
cd packaging/arch
makepkg -si
```

### 3. ソースから直接ビルド & インストール (`Makefile`)

```bash
make build
sudo make install
```

---

## 使い方 (Usage)

### ログイン画面 (SDDM / GDM) から起動
ログインマネージャのセッション選択で **`Nagi WM (凪)`** を選んでログインします（内部で `nagi-wm --tty` が起動します）。

### 既存の Wayland / X11 デスクトップ上でネスト起動（テスト・プレビュー）
```bash
nagi-wm --winit
```

### ログアウト・ロック・電源操作
壁紙の右クリックメニューから操作できます。ログアウト・再起動・シャットダウンは確認ダイアログを表示し、「キャンセル」を初期選択にします。クリック、Tab / 左右キーでの選択と Enter、Esc でのキャンセルに対応します。

ロックは `swaylock` を使用します。ソースからインストールした場合は別途 `sudo apt install swaylock` などで導入してください。`ext-session-lock-v1` により通常のウィンドウを隠し、ロック画面だけに入力を渡します。ロック画面が異常終了した場合もロックを維持します。再起動・シャットダウンは `systemctl reboot` / `systemctl poweroff` を実行し、システムの権限設定に従います。

### 本体設定 / テーマエディタを直接開く
壁紙の右クリックメニューから開けるほか、コマンドからも任意のタブを直接開けます:
```bash
nagi-settings                      # 本体設定
nagi-settings --tab theme-editor   # テーマエディタ
nagi-settings --tab launcher       # クイックランチャー編集
nagi-settings --tab wifi           # WiFi 設定
nagi-settings --tab bluetooth      # Bluetooth 設定
nagi-settings --tab wallpaper      # 壁紙設定
nagi-settings --tab power          # 省電力・バッテリー設定
```

### CLI コントローラ (`nagi-ctl`)
```bash
nagi-ctl status                    # 稼働状態・バッテリー(W)・ウィンドウ一覧をJSON出力
nagi-ctl theme sumi                # テーマをライブ切替 (nagi-dark / sumi / matcha / yozakura / kori / washi)
nagi-ctl wallpaper ~/Pictures/a.png
nagi-ctl volume +5                 # 音量 +5% (または mute)
nagi-ctl brightness -10            # 輝度 -10%
nagi-ctl reload                    # 設定とアプリ一覧を再読込
```

---

## マウス & キーボード操作一覧 (Controls)

### マウス操作
| 操作場所 | アクション | 動作 |
|---|---|---|
| **壁紙の空白部分** | **右クリック** | **Nagi ルートメニュー**（クイックランチャー・全アプリ・設定・テーマ等）を開く |
| **右上インジケータ** | **左クリック** | 各項目のミニポップアップ（スライダー・常駐アプリ復元・WiFi/BT切替）を開閉 |
| **右上 音量 / 輝度** | **ホイール回転** | ポップアップを開かずにその場で音量・画面輝度を ±5% 調整 |
| **右上 音量** | **中クリック** | ミュート切替 |
| **タイトルバー** | **ドラッグ / 右端ボタン** | ウィンドウ移動・画面端スナップ（左右半分 / 上端最大化 / 四隅1/4）・最小化 `−` / 最大化 `□` / 閉じる `×` |
| **ウィンドウ任意位置** | **`Super` + 左ドラッグ** | どこを掴んでもウィンドウ移動 |
| **ウィンドウ任意位置** | **`Super` + 右ドラッグ** | ウィンドウリサイズ |

### キーボードショートカット
| ショートカット | 動作 |
|---|---|
| `Super + Return` | ターミナルを起動 |
| `Super + B` | ブラウザを起動 |
| `Super + S` | 本体設定 (`nagi-settings`) を開く |
| `Super + T` | テーマエディタを開く |
| `Super + Space` / `Super + D` | カーソル位置にランチャーメニューを開く |
| `Super + Q` / `Alt + F4` | アクティブウィンドウを閉じる |
| `Super + M` | アクティブウィンドウを右上インジケータへ最小化 |
| `Super + F` / `Super + Up` | 最大化 / 元に戻す |
| `Super + Left / Right` | 画面の左半分 / 右半分へスナップ |
| `Alt + Tab` | ウィンドウのフォーカス巡回（最小化ウィンドウも復元） |
| `XF86Audio*` / `XF86MonBrightness*` | 音量・ミュート・画面輝度ハードウェアキー制御 |
| `Super + Shift + E` | Nagi WM を終了 |

---

## 設定ファイルとカスタムテーマ

- **本体設定**: `~/.config/nagi/config.toml`（初回起動時に自動生成）
- **カスタムテーマ**: `~/.config/nagi/themes/<slug>.toml`（システム共通テーマは `/usr/share/nagi-wm/themes/*.toml`）

---

## ライセンス (License)

[MIT License](./LICENSE) © 2026 mizofumi

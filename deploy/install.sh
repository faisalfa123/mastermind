#!/bin/sh
# ==============================================================================
#  🧠 Mastermind TUI Installer
#  Ultra-Lightweight App Manager for Odroid C2 / STB HG680P (DietPi / Debian)
# ==============================================================================
set -eu

REPO="faisalfa123/mastermind"
INSTALL_DIR="/usr/local/bin"
CONFIG_DIR="/etc/mastermind"
DATA_DIR="/var/lib/mastermind"
LOCKED_DIR="/var/lib/mastermind-locked"
APPS_DIR="/opt/mastermind/apps"
SYSTEMD_DIR="/etc/systemd/system"

# ------------------------------------------------------------------------------
# Colors & Helpers
# ------------------------------------------------------------------------------
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
NC='\033[0m'

msg_info() { printf "${CYAN}ℹ %s${NC}\n" "$1"; }
msg_ok()   { printf "${GREEN}✓ %s${NC}\n" "$1"; }
msg_warn() { printf "${YELLOW}⚠ %s${NC}\n" "$1"; }
msg_err()  { printf "${RED}✗ %s${NC}\n" "$1" >&2; }

# ------------------------------------------------------------------------------
# Pre-flight Checks
# ------------------------------------------------------------------------------
if [ "$(id -u)" -ne 0 ]; then
    msg_err "Installer ini harus dijalankan sebagai root (gunakan sudo sh install.sh)."
    exit 1
fi

# ------------------------------------------------------------------------------
# ------------------------------------------------------------------------------
# UI Engine: Whiptail / Dialog / Text Fallback
# ------------------------------------------------------------------------------
USE_CLI=0
DO_UPDATE_ONLY=0
for arg in "$@"; do
    case "$arg" in
        --cli|--text|-c) USE_CLI=1 ;;
        --update|-u) DO_UPDATE_ONLY=1 ;;
    esac
done

# Deteksi TTY interaktif: jangan pernah gunakan whiptail jika stdin dari pipe
IS_TTY=0
if [ -t 0 ] && [ -t 1 ]; then
    IS_TTY=1
fi

HAS_WHIP=0
if [ "$USE_CLI" -eq 0 ] && [ "$IS_TTY" -eq 1 ]; then
    if command -v whiptail >/dev/null 2>&1; then
        HAS_WHIP=1
        TUI="whiptail"
    elif command -v dialog >/dev/null 2>&1; then
        HAS_WHIP=1
        TUI="dialog"
    fi
fi

tui_read_line() {
    if [ -e /dev/tty ]; then
        read -r "$1" < /dev/tty || eval "$1=''"
    else
        read -r "$1" || eval "$1=''"
    fi
}

tui_msg() {
    title="$1"
    text="$2"
    if [ "$HAS_WHIP" -eq 1 ]; then
        "$TUI" --title "$title" --msgbox "$text" 12 65
    else
        printf "\n${BOLD}=== %s ===${NC}\n%s\n\nTekan Enter untuk lanjut..." "$title" "$text"
        _dummy=""
        tui_read_line _dummy
    fi
}

tui_yesno() {
    title="$1"
    prompt="$2"
    if [ "$HAS_WHIP" -eq 1 ]; then
        if "$TUI" --title "$title" --yesno "$prompt" 10 65; then
            return 0
        else
            return 1
        fi
    else
        printf "${BOLD}%s (y/n) [y]: ${NC}" "$prompt"
        res=""
        tui_read_line res
        case "${res:-y}" in
            [yY]*) return 0 ;;
            *) return 1 ;;
        esac
    fi
}

# ------------------------------------------------------------------------------
# Deteksi & Clean Upgrade dari Mastermind v1.0.0
# ------------------------------------------------------------------------------
TARGET_BIN="$INSTALL_DIR/mastermind"
IS_V1=0
if [ -f "$CONFIG_DIR/batasan.toml" ] || [ -f "$DATA_DIR/batasan.toml" ]; then
    IS_V1=1
elif [ -x "$TARGET_BIN" ]; then
    VER_OUT=$("$TARGET_BIN" --version 2>/dev/null || "$TARGET_BIN" 2>/dev/null | head -n1 || true)
    case "$VER_OUT" in
        *1.0.0*|*1.0.*) IS_V1=1 ;;
    esac
fi

if [ "$IS_V1" -eq 1 ]; then
    printf "\n${YELLOW}⚠ Mastermind v1.0.0 terdeteksi pada sistem ini!${NC}\n"
    printf "Pilih tindakan:\n"
    printf "  1) Pertahankan v1.0.0 (keluar tanpa mengubah apa pun)\n"
    printf "  2) Clean Upgrade ke v2.0.2 (hapus semua service & data v1, backup config ke /tmp)\n"
    printf "${BOLD}Pilihan [1/2]: ${NC}"
    v1_choice=""
    tui_read_line v1_choice
    case "${v1_choice:-1}" in
        2)
            BACKUP_DIR="/tmp/mastermind-v1-backup-$(date +%Y%m%d%H%M%S)"
            msg_info "Membackup konfigurasi v1 ke $BACKUP_DIR..."
            mkdir -p "$BACKUP_DIR"
            cp -a "$CONFIG_DIR" "$BACKUP_DIR/" 2>/dev/null || true
            msg_info "Menghentikan & menghapus service v1..."
            for svc in "$SYSTEMD_DIR"/mastermind*.service; do
                [ -e "$svc" ] || continue
                sname=$(basename "$svc")
                systemctl stop "$sname" 2>/dev/null || true
                systemctl disable "$sname" 2>/dev/null || true
                rm -f "$svc"
            done
            systemctl daemon-reload
            msg_info "Membersihkan data v1 ($DATA_DIR, $LOCKED_DIR, $CONFIG_DIR)..."
            rm -rf "${DATA_DIR:?}/"* "${LOCKED_DIR:?}/"* "${CONFIG_DIR:?}/"* 2>/dev/null || true
            rm -f "$TARGET_BIN"
            msg_ok "Clean up v1.0.0 selesai! Melanjutkan instalasi v2.0.2..."
            ;;
        *)
            msg_info "Mempertahankan Mastermind v1.0.0. Keluar."
            exit 0
            ;;
    esac
fi

# ------------------------------------------------------------------------------
# Deteksi & Opsi Instalasi Web Server (Caddy / Nginx)
# ------------------------------------------------------------------------------
detect_or_install_webserver() {
    if systemctl is-active --quiet nginx 2>/dev/null; then
        msg_ok "Web server Nginx terdeteksi aktif."
        return 0
    elif systemctl is-active --quiet caddy 2>/dev/null; then
        msg_ok "Web server Caddy terdeteksi aktif."
        return 0
    fi

    printf "\n${YELLOW}⚠ Tidak ada web server (Nginx/Caddy) yang sedang berjalan.${NC}\n"
    printf "Pilih web server untuk reverse proxy (/p/<slug>/):\n"
    printf "  1) Caddy   (+ Auto-HTTPS, config simpel | - Binary lebih besar)\n"
    printf "  2) Nginx   (+ Sangat ringan di STB/ARM64 | - Config SSL manual)\n"
    printf "  3) Lewati  (Jalankan Mastermind standalone di port 8443)\n"
    printf "${BOLD}Pilihan [1/2/3] (default 1): ${NC}"
    ws_choice=""
    tui_read_line ws_choice
    case "${ws_choice:-1}" in
        1)
            msg_info "Menginstall Caddy..."
            apt-get update -qq && apt-get install -y -qq caddy || msg_warn "Gagal install Caddy, lanjutkan standalone."
            systemctl enable --now caddy 2>/dev/null || true
            ;;
        2)
            msg_info "Menginstall Nginx..."
            apt-get update -qq && apt-get install -y -qq nginx || msg_warn "Gagal install Nginx, lanjutkan standalone."
            systemctl enable --now nginx 2>/dev/null || true
            ;;
        *)
            msg_info "Melewati instalasi web server (mode standalone)."
            ;;
    esac
}
detect_or_install_webserver

# ------------------------------------------------------------------------------
# Quick Update Check jika Mastermind sudah terpasang
# ------------------------------------------------------------------------------
if [ "$DO_UPDATE_ONLY" -eq 1 ] || { [ -f "$TARGET_BIN" ] && [ -f "$CONFIG_DIR/mastermind.toml" ]; }; then
    do_quick_update=0
    if [ "$DO_UPDATE_ONLY" -eq 0 ]; then
        printf "\n${GREEN}🧠 Mastermind terdeteksi sudah terpasang di %s!${NC}\n" "$TARGET_BIN"
        printf "${CYAN}Apakah Anda hanya ingin memperbarui (update) binary ke versi rilis terbaru tanpa mengubah konfigurasi akun/port? (Y/n) [Y]: ${NC}"
        ans=""
        tui_read_line ans
        case "${ans:-Y}" in
            [yY]*) do_quick_update=0 ;;
            *) do_quick_update=1 ;;
        esac
    fi

    if [ "$do_quick_update" -eq 0 ]; then
        msg_info "1. Menghentikan service Mastermind..."
        systemctl stop mastermind-web mastermind-helper 2>/dev/null || true

        msg_info "2. Mengunduh binary arm64 rilis terbaru dari GitHub ($REPO)..."
        TMP_UPDATE="/tmp/mastermind-update"
        DOWNLOAD_URL="https://github.com/$REPO/releases/latest/download/mastermind-linux-arm64"
        curl -fsSL "$DOWNLOAD_URL" -o "$TMP_UPDATE"
        chmod +x "$TMP_UPDATE"

        msg_info "3. Memasang binary baru ke $TARGET_BIN..."
        install -m 0755 "$TMP_UPDATE" "$TARGET_BIN"
        rm -f "$TMP_UPDATE"

        msg_info "4. Me-restart service Mastermind..."
        systemctl daemon-reload
        systemctl start mastermind-helper mastermind-web

        msg_ok "Pembaruan Mastermind berhasil diselesaikan!"
        exit 0
    fi
fi

# ------------------------------------------------------------------------------
# Banner Sambutan
# ------------------------------------------------------------------------------
clear 2>/dev/null || true
printf "${CYAN}================================================================${NC}\n"
printf "${YELLOW}${BOLD}   🧠 MASTERMIND INSTALLER & SETUP WIZARD (TUI)${NC}\n"
printf "${CYAN}   Ultra-Lightweight App Manager for Odroid C2 / STB HG680P${NC}\n"
printf "${CYAN}================================================================${NC}\n\n"

tui_msg "Mastermind Installer" "Selamat datang di installer Mastermind!\n\nMastermind adalah App Manager native ultra-ringan (Rust) khusus untuk Odroid C2 / STB HG680P (DietPi/Debian).\n\nWizard ini akan memandu Anda memasang binary, mengonfigurasi IP bind, akun admin 2FA, dan notifikasi email Gmail."

# ------------------------------------------------------------------------------
# 1. Lokasi Binary
# ------------------------------------------------------------------------------
BIN_FILE=""
if [ -n "${1:-}" ] && [ -f "$1" ]; then
    BIN_FILE="$1"
    msg_info "Menggunakan binary dari argumen: $BIN_FILE"
elif [ -f "./mastermind-linux-arm64" ]; then
    BIN_FILE="./mastermind-linux-arm64"
    msg_info "Menggunakan binary lokal ./mastermind-linux-arm64"
elif [ -f "./target/release/mastermind" ]; then
    BIN_FILE="./target/release/mastermind"
    msg_info "Menggunakan binary lokal ./target/release/mastermind"
fi

if [ -z "$BIN_FILE" ]; then
    msg_info "Mengunduh rilis binary Mastermind dari GitHub ($REPO)..."
    TMP_DIR="$(mktemp -d /tmp/mm-install.XXXXXX)"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    DOWNLOAD_URL="https://github.com/$REPO/releases/latest/download/mastermind-linux-arm64"
    if curl -fsSL "$DOWNLOAD_URL" -o "$TMP_DIR/mastermind"; then
        chmod +x "$TMP_DIR/mastermind"
        BIN_FILE="$TMP_DIR/mastermind"
    else
        msg_err "Gagal mengunduh $DOWNLOAD_URL."
        msg_err "Silakan letakkan binary mastermind-linux-arm64 di direktori saat ini atau jalankan: sh install.sh <path-to-binary>"
        exit 1
    fi
fi

# ------------------------------------------------------------------------------
# 2. Setup System User, Directories, & Binary
# ------------------------------------------------------------------------------
msg_info "Membuat user sistem 'mastermind' dan direktori..."
if ! id mastermind >/dev/null 2>&1; then
    useradd --system --no-create-home --shell /usr/sbin/nologin mastermind
    msg_ok "User 'mastermind' berhasil dibuat."
fi

install -d -m 0755 "$INSTALL_DIR"
install -m 0755 "$BIN_FILE" "$INSTALL_DIR/mastermind"
msg_ok "Binary terpasang di $INSTALL_DIR/mastermind"

install -d -m 0750 -o root -g mastermind "$CONFIG_DIR" "$CONFIG_DIR/tls"
install -d -m 0750 -o mastermind -g mastermind "$DATA_DIR"
install -d -m 0755 -o root -g root "$LOCKED_DIR" /opt/mastermind "$APPS_DIR"
msg_ok "Direktori data dan blacklist siap."

# ------------------------------------------------------------------------------
# 3. Setup Systemd Unit Services
# ------------------------------------------------------------------------------
msg_info "Memasang service systemd..."
HELPER_SVC="$SYSTEMD_DIR/mastermind-helper.service"
WEB_SVC="$SYSTEMD_DIR/mastermind-web.service"

cat > "$HELPER_SVC" <<'END_HELPER'
[Unit]
Description=Mastermind privileged helper (closed command set, no network)
After=local-fs.target

[Service]
ExecStart=/usr/local/bin/mastermind helper
Environment=MASTERMIND_CONFIG=/etc/mastermind/config.toml
User=root
Group=mastermind
UMask=0007
RuntimeDirectory=mastermind
RuntimeDirectoryMode=0770
Restart=always
PrivateNetwork=yes
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_UNIX
MemoryMax=32M

[Install]
WantedBy=multi-user.target
END_HELPER

cat > "$WEB_SVC" <<'END_WEB'
[Unit]
Description=Mastermind web UI
After=network-online.target mastermind-helper.service
Wants=network-online.target
Requires=mastermind-helper.service

[Service]
ExecStart=/usr/local/bin/mastermind serve
Environment=MASTERMIND_CONFIG=/etc/mastermind/config.toml
User=mastermind
Group=mastermind
Restart=always
RestartSec=3
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ReadWritePaths=/var/lib/mastermind
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
RestrictNamespaces=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
CapabilityBoundingSet=
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallFilter=~@privileged @resources
MemoryMax=48M

[Install]
WantedBy=multi-user.target
END_WEB

if command -v systemctl >/dev/null 2>&1; then
    systemctl daemon-reload 2>/dev/null || true
    msg_ok "Systemd units berhasil dipasang."
fi

# ------------------------------------------------------------------------------
# 4. Jalankan TUI Setup Wizard (IP, Admin, Gmail)
# ------------------------------------------------------------------------------
printf "\n"
msg_info "Memulai Setup Wizard Mastermind interaktif..."
"$INSTALL_DIR/mastermind" setup

# ------------------------------------------------------------------------------
# 5. Aktifkan Service Systemd
# ------------------------------------------------------------------------------
if command -v systemctl >/dev/null 2>&1; then
    if tui_yesno "Aktifkan Service Sekarang?" "Apakah Anda ingin mengaktifkan dan menjalankan Mastermind sekarang?\n(systemctl enable --now mastermind-helper mastermind-web)"; then
        msg_info "Menjalankan service Mastermind..."
        systemctl enable --now mastermind-helper mastermind-web 2>/dev/null || true
        sleep 2
        if systemctl is-active --quiet mastermind-web 2>/dev/null; then
            msg_ok "Mastermind Web Server AKTIF & BERJALAN!"
        else
            msg_warn "Service dimulai. Cek status dengan: systemctl status mastermind-web"
        fi
    fi
fi

printf "\n${GREEN}${BOLD}🎉 Pemasangan Selesai!${NC}\n"

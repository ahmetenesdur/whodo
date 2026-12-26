#!/usr/bin/env python3
"""Terminal dashboard for omp and Paseo agents: who needs you, what they do and what they cost.

It lists an omp in a terminal once it got its first message, and the agents in Paseo if Paseo is running and its paseo
command is on your PATH. It only watches, except for what you confirm by hand: messaging or stopping an agent, and
answering its permission requests.

whodo                               open the screen (q quits, ? explains it); prints a plain list when piped
whodo --add-machine me@server [NAME]
                                    check a computer you reach with SSH, and show its agents too
whodo --json                        machine-readable snapshot of this computer, always in English
whodo --init-config                 write a commented example configuration, unless there is one
whodo --version                     show the version
whodo --help                        show this text

Files, both optional:
~/.config/whodo/config.ini         yours to edit: other machines, names for the jobs of your own projects
~/.local/state/whodo/state.json    what whodo remembers: sorting, language, when you last looked
XDG_CONFIG_HOME and XDG_STATE_HOME move them.

Other machines need Python 3.9 or later, and Paseo or omp, but not whodo. To take one off the screen, delete its lines
in config.ini.

Language: English or Turkish, from the system's settings. The l key switches it; WHODO_LANG=en|tr overrides both.
NO_COLOR=1 turns colors off. PASEO_HOME, CLAUDE_CONFIG_DIR and CODEX_HOME are respected. The window needs at least 32
columns and 12 rows.

Problems and ideas: https://github.com/ahmetenesdur/whodo/issues
"""
import collections, configparser, ctypes, curses, datetime, glob, json, locale, os, re, resource, select, shlex, shutil, signal, sqlite3, stat, subprocess, sys, tempfile, termios, textwrap, threading, time, unicodedata, urllib.parse
from concurrent.futures import ThreadPoolExecutor, wait

__version__ = "0.10.0"
HOME = os.path.expanduser("~")
DB = HOME + "/.omp/run/daemon/daemon.db"
PASEO = os.environ.get("PASEO_HOME") or HOME + "/.paseo"
CLAUDE = os.environ.get("CLAUDE_CONFIG_DIR") or HOME + "/.claude"
CODEX = os.environ.get("CODEX_HOME") or HOME + "/.codex"


def base_folder(variable, default):
    """whodo's folder under an XDG base directory; the standard says to ignore relative paths."""
    path = os.environ.get(variable, "")
    return os.path.join(path if os.path.isabs(path) else HOME + default, "whodo")


CONFIG = base_folder("XDG_CONFIG_HOME", "/.config") + "/config.ini"
STATE = base_folder("XDG_STATE_HOME", "/.local/state") + "/state.json"
MAC = sys.platform == "darwin"  # otherwise Linux
EVERY = 3  # seconds between refreshes
TAIL = 600_000  # bytes at the end of a session that tell what it is doing now
UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
CORES = os.cpu_count()


# ---------------------------------------------------------------- language

TURKISH = {
    "My agents": "Agent'larım",
    "COST TODAY": "BUGÜNKÜ HARCAMA",
    "by hour": "saat saat",
    "highest %s at %02d:00": "en çok %s, saat %02d:00",
    "highest %.0f%% in the last %s": "en yüksek %%%.0f, son %s",
    "y": "e",
    "n": "h",
    "allow or deny": "izin ver / reddet",
    "PERMISSION: ": "İZİN: ",
    "Allow this?": "İzin veriyor musun?",
    "yes, allow": "evet, izin ver",
    "no, deny": "hayır, reddet",
    "decide later": "sonra karar ver",
    "read the rest first": "önce devamını oku",
    "Only a part of it is known here, so it cannot be allowed. Decide in Paseo, or deny it.": "Burada yalnızca bir kısmı biliniyor, bu yüzden izin verilemez. Paseo'da karar ver veya reddet.",
    "Allowed: ": "İzin verildi: ",
    "Denied: ": "Reddedildi: ",
    "Nothing decided, the agent keeps waiting": "Karar verilmedi, agent bekliyor",
    "It is not asking for permission": "İzin istemiyor",
    "It asks a question. Press p to answer it in Paseo": "Soru soruyor. p ile Paseo'da açıp cevapla",
    "answer in Paseo": "Paseo'da cevapla",
    "open in Paseo": "Paseo'da aç",
    "Opening in Paseo: ": "Paseo'da açılıyor: ",
    "Could not open Paseo on this computer": "Bu bilgisayarda Paseo açılamadı",
    "Go to the selected agent, to read all of it or to answer its question: opens it in the Paseo app, or brings its terminal to the front": "Seçili agent'a git: hepsini okumak veya sorusunu cevaplamak için. Paseo uygulamasında açar veya terminalini öne getirir",
    "Done, your turn (%s)": "Bitti, sıra sende (%s)",
    "Same file": "Aynı dosya",
    "%s, changed by %s": "%s, değiştirenler: %s",
    "%s, also changed by %s": "%s, onu da değiştiren: %s",
    ", and %d more files": ", ve %d dosya daha",
    " and ": " ve ",
    "Only what runs without it is listed": "Yalnızca onsuz çalışanlar listede",
    "go to its terminal": "terminaline git",
    "answer in its terminal": "terminalinde cevapla",
    "To-do list": "Yapacakları",
    "%d of %d done": "%d / %d bitti",
    ", now: %s": ", şu an: %s",
    "not known": "bilinmiyor",
    "omp session": "omp oturumu",
    "It runs outside Paseo, so you can only talk to it in its own terminal. Press p to go there": "Paseo dışında çalışıyor, ona yalnızca kendi terminalinden ulaşılır. Gitmek için p",
    "It runs in a terminal on %s": "%s üzerindeki bir terminalde çalışıyor",
    "In front now: %s": "Öne getirildi: %s",
    "It runs in %s": "Çalıştığı yer: %s",
    "terminal %s": "terminal %s",
    "Rex, session %s": "Rex, %s oturumu",
    "Rex. To let p switch its tabs, turn on Remote Control in Rex: Settings, General": "Rex. p'nin sekme değiştirmesi için Rex'te Remote Control'ü aç: Settings, General",
    "another program": "başka bir program",
    "a terminal that is closed": "kapanmış bir terminal",
    "Paseo is off, data %s": "Paseo kapalı, bilgi %s",
    "! No answer, data %s": "! Yanıt yok, bilgi %s",
    "sends something whodo cannot read": "whodo'nun okuyamadığı bir şey gönderiyor",
    "no news from it, trying again": "haber gelmiyor, yeniden deneniyor",
    "This terminal (TERM=%s) cannot show the screen: %s. For a plain list: whodo | cat": "Bu terminal (TERM=%s) ekranı gösteremiyor: %s. Düz liste için: whodo | cat",
    "%d needs you": "%d seni bekliyor",
    "%d need you": "%d seni bekliyor",
    "%d working": "%d çalışıyor",
    "%d waiting": "%d bekliyor",
    "%d idle": "%d boşta",
    "Enter for more": "Tamamı için Enter",
    "Welcome. ↑ ↓ choose an agent, Enter looks inside, ? explains the rest.": "Hoş geldin. ↑ ↓ agent seçer, Enter içine bakar, ? gerisini anlatır.",
    "LOOK AROUND": "BAKMAK İÇİN",
    "ACT ON AN AGENT": "AGENT'A BİR ŞEY YAPMAK İÇİN",
    "THE PROGRAM": "PROGRAM",
    "Could not answer %s. If it still asks, press a to try again": "Cevap iletilemedi: %s. Hâlâ soruyorsa a ile yeniden dene",
    "Allow or deny what the selected agent asks for. Shows the whole request first.": "Seçili agent'ın istediğine izin ver veya reddet. Önce isteğin tamamını gösterir.",
    "ASKS FOR": "İSTEDİĞİ",
    "i": "b",
    "Switch to Turkish / Türkçe": "İngilizceye geç / English",
    "Kernel and small jobs": "Çekirdek ve küçük işler",
    "Linux kernel": "Linux çekirdeği",
    "%d s": "%d sn",
    "%d min": "%d dk",
    "%d h": "%d saat",
    "%d d": "%d gün",
    "just now": "az önce",
    " ago": " önce",
    "Untitled session": "Adsız oturum",
    "Android emulator": "Android emülatörü",
    "Type check": "Kod denetimi",
    "Tests": "Test",
    "App server": "Uygulama sunucusu",
    "iOS build": "iOS derlemesi",
    "Rust build": "Rust derlemesi",
    "Trying it on a phone": "Telefonda deniyor",
    "Running tests": "Test çalıştırıyor",
    "Building": "Derliyor",
    "Checking code": "Kodu denetliyor",
    "Saving its changes": "Değişikliklerini kaydediyor",
    "Talking to other agents": "Diğer agent'larla konuşuyor",
    "Preparing files": "Dosya hazırlıyor",
    "Fetching from the web": "İnternetten veri alıyor",
    "Working on GitHub": "GitHub'da çalışıyor",
    "Running a script": "Betik çalıştırıyor",
    "Reading code and logs": "Kod ve kayıt okuyor",
    "Running a command": "Komut çalıştırıyor",
    "Editing files": "Dosya düzenliyor",
    "Reading code": "Kod okuyor",
    "Running code": "Kod çalıştırıyor",
    "Searching the web": "İnternette araştırıyor",
    "Waiting": "Bekliyor",
    "Asking you a question": "Sana soru soruyor",
    "Updating its to-do list": "Yapılacakları güncelliyor",
    "Using a terminal": "Terminal kullanıyor",
    "Setting a reminder": "Hatırlatıcı ayarlıyor",
    "Using a tool: ": "Araç kullanıyor: ",
    "Working": "Çalışıyor",
    "Needs your permission": "Senden izin bekliyor",
    "Failed and stopped": "Hata verdi ve durdu",
    "Done, a job is still running": "Bitti, arka planda işi sürüyor",
    "Done, not viewed (%s)": "Bitti, bakılmadı (%s)",
    "Idle (%s)": "Boşta (%s)",
    "Status: ": "Durumu: ",
    "Problem in %s": "%s dosyasında sorun var",
    "[%s]: sections are called [load.something], [wait.something] or [machine.something]": "[%s]: bölüm adları [load.birsey], [wait.birsey] ya da [machine.birsey] olmalı",
    "[%s]: unknown setting '%s'; valid ones are %s": "[%s]: '%s' diye bir ayar yok; olabilecekler: %s",
    "[%s]: '%s' is missing": "[%s]: '%s' eksik",
    "It exists already and was not changed: %s": "Zaten var, dokunulmadı: %s",
    "Written: %s": "Yazıldı: %s",
    "Could not write %s: %s": "%s yazılamadı: %s",
    "Checking code for errors": "Kodu hatalara karşı denetliyor",
    "Building the iOS app": "iOS uygulamasını derliyor",
    "Waiting for its subagents": "Alt agent'larının işini bekliyor",
    "Its background job is running": "Arka planda işi sürüyor",
    "Waiting for its background job": "Arka plandaki işini bekliyor",
    "Waiting for an update (%s)": "Haber bekliyor (%s)",
    "Turn ended, no jobs running (%s)": "Turunu bitirdi, işi yok (%s)",
    "No answer from the model (%s)": "Modelden cevap gelmiyor (%s)",
    "Thinking": "Düşünüyor",
    "Working, details unavailable": "Çalışıyor, ayrıntısı okunamadı",
    " (app)": " (uygulama)",
    "iPhone simulator": "iPhone simülatörü",
    "macOS file indexing (Spotlight)": "macOS dosya arama dizini (Spotlight)",
    "omp (other sessions)": "omp (diğer oturumlar)",
    "Node processes nobody here started": "Sahibi bulunamayan Node işleri",
    "Failing repeatedly": "Arka arkaya hata alıyor",
    "Memory is low": "Bellek azaldı",
    "The computer may slow down": "Bilgisayar yavaşlayabilir",
    "Disk space is low": "Diskte yer azaldı",
    "%.0f GB left": "%.0f GB kaldı",
    "Highest load, %.0f%%": "Bilgisayarı en çok bu yoruyor, %%%.0f",
    "Silent for %s, may be stuck": "%s sessiz, takılmış olabilir",
    "NEEDS YOU": "SENİ BEKLİYOR",
    "WORKING": "ÇALIŞIYOR",
    "WAITING": "BEKLİYOR",
    "IDLE": "BOŞTA",
    "name": "ad",
    "load": "yük",
    "cost": "harcama",
    "Select a row (PgUp / PgDn to go faster)": "Satır seç (PgUp / PgDn ile hızlı)",
    "Open or close the selected row's details": "Seçili satırın ayrıntısını aç, kapat",
    "Go back, clear the search": "Geri dön, aramayı temizle",
    "Search by name, project, machine, activity or tool": "Ara: ad, proje, makine, yaptığı iş veya araç",
    "Sort by name, load or cost": "Sırala: ada, yüke, harcamaya göre",
    "Show all idle agents, or only the latest results you have not viewed": "Boştaki agent'ların hepsini veya yalnızca bakmadığın son sonuçları göster",
    "Write to the selected agent. Does not interrupt its work; asks before sending.": "Seçili agent'a mesaj yaz. Çalışmasını kesmez; göndermeden önce sorar.",
    "Stop the selected agent; asks first. It is not deleted, a message resumes it.": "Seçili agent'ın işini durdur; önce sorar. Agent silinmez, mesajla devam eder.",
    "Overview: who finished while you were away or in the last hour, who may be stuck, today's cost and your limits": "Özet: sen yokken veya son bir saatte kim bitirdi, kim takılmış olabilir, bugünkü harcama ve limitlerin",
    "Send a notification when an agent needs you (on, off)": "Biri seni beklerse bildirim gönder (aç, kapat)",
    "Refresh now": "Hemen yenile",
    "One step back; closes the program on the main screen. Agents keep working.": "Bir adım geri; ana ekranda programı kapatır. Agent'lar çalışmaya devam eder.",
    "Close the program from anywhere": "Nerede olursan ol programı kapat",
    "GROUPS": "GRUPLAR",
    "Needs you": "Seni bekliyor",
    "Asks for permission, has a question, or failed and stopped. Look here first.": "İzin istiyor, soru soruyor veya hata verip durdu. Önce buna bak.",
    "Doing something right now": "Şu an iş yapıyor",
    "Has a task but waits for its turn, for news or for another job": "Görevi var; sıra, haber ya da başka bir iş bekliyor",
    "Idle": "Boşta",
    "Finished. 'Not viewed': its result was not opened in Paseo yet. 'Your turn': it waits in its terminal for your next message.": "İşi bitti. 'Bakılmadı': sonucu Paseo'da henüz açılmadı. 'Sıra sende': terminalinde yeni mesajını bekliyor.",
    "Other load": "Agent dışı",
    "What else keeps the computer busy. Press Enter to see what is inside.": "Bilgisayarı yoran diğer işler. Enter ile içinde ne olduğunu gör.",
    "COLUMNS": "SÜTUNLAR",
    "Load": "Yük",
    "Share of its computer's whole processor. The small graph is the last half minute.": "Bilgisayarının işlemcisinin yüzde kaçını kullandığı. Küçük grafik son yarım dakikadır.",
    "Memory": "Bellek",
    "RAM in use": "Kullandığı RAM",
    "Cost": "Harcama",
    "Since the session began, subagents included. An estimate at API prices; a subscription is billed differently.": "Oturumun başından beri, alt agent'larıyla birlikte. API fiyatıyla yaklaşıktır; abonelikte fatura farklıdır.",
    "Today": "Bugün",
    "Estimated cost of every omp session on a computer since midnight, archived and closed ones included": "Bilgisayardaki bütün omp oturumlarının gece yarısından beri harcaması; arşivlediklerin ve kapattıkların dahil",
    "macOS makes new files searchable. Grows when agents write many files, and ends by itself.": "macOS yeni dosyaları aranabilir yapıyor. Agent'lar çok dosya yazınca artar, kendiliğinden biter.",
    "The system's own work.": "Sistemin kendi işleri.",
    "Everything too small to list alone, and the system kernel's own work.": "Tek tek küçük olan her şey ve sistem çekirdeğinin kendi işi.",
    "omp sessions opened in a terminal, outside Paseo.": "Paseo dışında, terminalde açılmış omp oturumları.",
    "Neither Paseo nor omp was found. Install one of them, then press r to try again.": "Paseo da omp de bulunamadı. Birini kur, sonra r ile yeniden dene.",
    "Paseo is not responding. Retrying automatically.": "Paseo yanıt vermiyor. Kendiliğinden yeniden deneniyor.",
    "Paseo is not running": "Paseo kapalı",
    "Open the Paseo app, or run: paseo start": "Paseo uygulamasını aç veya şunu çalıştır: paseo start",
    "Your agents appear here as soon as it is up.": "Açılınca agent'ların burada kendiliğinden görünür.",
    "Paseo is not running, data is from %s": "Paseo kapalı, bilgiler %s kalma",
    "here": "burada",
    "Machine": "Makine",
    "connecting…": "bağlanılıyor…",
    "not reachable": "ulaşılamıyor",
    "not reachable, trying again": "ulaşılamıyor, yeniden deneniyor",
    "no computer has this address: %s": "bu adreste bilgisayar yok: %s",
    "wants a password. Give it your key, once: ssh-copy-id %s": "şifre istiyor. Anahtarını bir kez ver: ssh-copy-id %s",
    "not confirmed yet. Connect once: ssh %s": "henüz onaylanmadı. Bir kez bağlan: ssh %s",
    "its identity changed! Check why before you go on: ssh %s": "kimliği değişmiş! Devam etmeden nedenine bak: ssh %s",
    "needs Python 3.9 or later": "Python 3.9 veya üstü gerekiyor",
    "neither Paseo nor omp was found": "Paseo da omp de bulunamadı",
    "Connecting to %s…": "%s adresine bağlanılıyor…",
    "Not added. %s: %s": "Eklenmedi. %s: %s",
    "SSH works without a password": "SSH şifresiz çalışıyor",
    "Connected. Open agents: %d": "whodo oraya bakabiliyor, açık agent: %d",
    "Paseo is not running there; its agents appear once it is": "Orada Paseo kapalı; açılınca agent'ları görünür",
    "Added as '%s' to %s": "'%s' adıyla eklendi: %s",
    "Open whodo to see it. If it is open already, restart it.": "Görmek için whodo'yu aç. Zaten açıksa kapatıp yeniden aç.",
    "This machine is already there, as '%s'": "Bu makine zaten ekli, adı '%s'",
    "and %d more machines": "ve %d makine daha",
    "Machines": "Makineler",
    "Other computers whose agents join this screen. Add one with: whodo --add-machine me@server": "Agent'ları bu ekrana katılan başka bilgisayarlar. Eklemek için: whodo --add-machine ben@sunucu",
    "[%s]: '%s' takes one name or address, as in: ssh NAME. Ports and keys belong in ~/.ssh/config": "[%s]: '%s' tek bir ad veya adres alır; ssh AD yazarken kullandığın gibi. Port ve anahtar ~/.ssh/config dosyasına yazılır",
    "[%s]: another machine is already called '%s'": "[%s]: '%s' adında başka bir makine zaten var",
    "%.0f%%": "%%%.0f",
    "MY AGENTS": "AGENT'LARIM",
    "Neither Paseo nor omp was found. Install one of them first.": "Paseo da omp de bulunamadı. Önce birini kur.",
    "! Paseo is not responding, data is from %s": "! Paseo yanıt vermiyor, bilgiler %s kalma",
    "notifications on": "bildirim açık",
    "very busy": "çok yoğun",
    "busy": "yoğun",
    "calm": "rahat",
    "CPU": "İşlemci",
    "%.0f%% %s": "%%%.0f %s",
    "agents %.0f%%": "agent'lar %%%.0f",
    "%d%% used": "%%%d dolu",
    "Today ": "Bugün ",
    "counting": "hesaplanıyor",
    "%.0f GB free": "%.0f GB boş",
    "and %d more": "ve %d uyarı daha",
    "%d finished since you last looked": "Son bakışından beri %d agent bitirdi",
    "%d may be stuck": "%d takılmış olabilir",
    "Project": "Proje",
    "Doing": "Ne yapıyor",
    "▾ Load": "▾ Yük",
    "▾ Cost": "▾ Harcama",
    "Nothing matches “%s”. Esc clears the search.": "“%s” için sonuç yok. Esc ile temizle.",
    "No open agents. Start one in Paseo or with omp, and it shows up here.": "Şu an açık agent yok. Paseo'da veya omp ile bir agent başlatınca burada görünür.",
    "OTHER LOAD": "AGENT DIŞI YÜKLER",
    "↓ %d more": "↓ %d satır daha",
    "↑ more above": "↑ yukarıda devamı var",
    "Search: %s▏": "Ara: %s▏",
    "%d / %d agents   Enter done   Esc cancel": "%d / %d agent   Enter tamam   Esc vazgeç",
    "clear search (%s)": "aramayı temizle (%s)",
    "details": "ayrıntı",
    "search": "ara",
    "quit": "çıkış",
    "all keys": "tüm tuşlar",
    "message": "mesaj yaz",
    "stop": "durdur",
    "Asks for": "İstediği",
    "Reply": "Cevabı",
    "Task": "Görevi",
    "↓ PgDn, %d more": "↓ PgDn, %d satır daha",
    "↑ PgUp for more": "↑ PgUp ile yukarı",
    "last active ": "son hareketi ",
    "RESOURCES": "KAYNAKLAR",
    "last %s": "son %s",
    "Warning": "Uyarı",
    "Most of its latest attempts failed": "Son denemelerinin çoğu hata verdi",
    "   process not found, load and memory incomplete": "   süreci bulunamadı, yük ve bellek eksik",
    "%s   today %s%s": "%s   bugün %s%s",
    "   subagents' share %s": "   alt agent'ların payı %s",
    "%s, thinking level %s": "%s, düşünme düzeyi %s",
    "Context": "Dolu hafıza",
    "%dk tokens": "%d bin token",
    "Subagents": "Alt agent",
    "%d working: %s   %d in total": "%d çalışıyor: %s   toplam %d",
    "none working, %d in total": "çalışan yok, toplam %d",
    "Tools": "Araçları",
    "Open services": "Açık servisi",
    "Paseo ID": "Paseo no",
    "TASK": "GÖREVİ",
    "LATEST PROMPT": "SON GELEN MESAJ",
    "LATEST REPLY": "SON CEVABI",
    "RUNNING JOBS": "ÇALIŞAN İŞLERİ",
    "INSIDE": "İÇİNDEKİLER",
    "time, load, memory": "süre, yük, bellek",
    "LATEST STEPS": "SON ADIMLARI",
    "newest first": "en yenisi üstte",
    "back": "geri",
    "previous / next": "önceki / sonraki",
    "OVERVIEW": "ÖZET",
    "since %s, last %s": "%s sonrası, son %s",
    "▲ NEEDS YOU": "▲ SENİ BEKLİYOR",
    "! MAY BE STUCK": "! TAKILMIŞ OLABİLİR",
    "○ FINISHED": "○ BİTİRENLER",
    "No final message": "Son bir söz bırakmadı",
    "No agent finished or got stuck in this time.": "Bu sürede biten ya da takılan agent yok.",
    "Its current work is interrupted. The agent is kept, and a message resumes it.": "Şu anki işi yarıda kalır. Agent silinmez; mesaj yazarsan devam eder.",
    "Idle, your message starts it again": "Boşta, mesajınla yeniden başlar",
    "Does not interrupt its work": "Çalışmasını kesmez, araya alır",
    "STOP: ": "DURDUR: ",
    "MESSAGE: ": "MESAJ: ",
    "Stop this agent?": "Durdurulsun mu?",
    "Send this message?": "Gönderilsin mi?",
    "yes, stop": "evet, durdur",
    "yes, send": "evet, gönder",
    "cancel": "vazgeç",
    "continue": "devam",
    "cancel, keep my text": "vazgeç, yazdığım dursun",
    "▲ %d waiting for you · whodo": "▲ %d seni bekliyor · whodo",
    "Window too small: %d×%d": "Pencere küçük: %d×%d",
    "Limits": "Limitler",
    "used": "doldu",
    "overview": "özet",
    "  %d hidden": "  %d gizli",
    ", %d not viewed": ", %d bakılmadı",
    ", i to show": ", b ile göster",
    "LIMITS": "LİMİTLER",
    "used, and time until reset": "dolan kısım ve sıfırlanmasına kalan süre",
    "%d accounts": "%d hesap",
    "used, resets in": "dolan, sıfırlanması",
    "%dh": "%dsa",
    "%dd": "%dgn",
    "%s limit almost used up": "%s limiti dolmak üzere",
    "%s used, next reset in %s": "%s doldu, ilk sıfırlanma %s sonra",
    "How much of your subscriptions is used, all accounts of a provider together: of 5 hours and of 7 days. Each account is in the overview (o).":
        "Aboneliklerinin ne kadarı doldu; bir sağlayıcıdaki bütün hesapların ortalaması, 5 saatlik ve 7 günlük. Hesap hesap görmek için özet (o).",
    "Needs at least 32×12": "En az 32×12 gerekli",
    "Space": "Boşluk",
    "more": "devamı",
    "to the top": "başa dön",
    "Enlarge it or press q": "Büyüt ya da q ile çık",
    "Looking at your agents…": "Agent'lara bakılıyor…",
    "try again": "yeniden dene",
    "Select an agent first": "Önce bir agent seç",
    "It is not running": "Zaten çalışmıyor",
    "Cancelled, nothing was sent": "Vazgeçildi, bir şey gönderilmedi",
    "Cancelled, the agent keeps working": "Vazgeçildi, agent çalışıyor",
    "Sending…": "Gönderiliyor…",
    "Stopping…": "Durduruluyor…",
    "Stopped: ": "Durduruldu: ",
    "Could not stop %s. It may still be running, press x to try again": "Durdurulamadı: %s. Hâlâ çalışıyor olabilir, x ile yeniden dene",
    "Message sent: ": "Mesaj gitti: ",
    "Message not sent: %s. Your text is kept, press m to try again": "Mesaj gitmedi: %s. Yazdığın duruyor, m ile yeniden dene",
    "Refreshing": "Yenileniyor",
    "Notifications on: you will hear when an agent needs you": "Bildirim açık: biri seni beklerse haber veririm",
    "Notifications off": "Bildirim kapalı",
    "Sorted by ": "Sıralama: ",
    "Showing all idle agents": "Boştaki agent'ların hepsi gösteriliyor",
    "Showing only the latest results": "Yalnızca son sonuçlar gösteriliyor",
    "URGENT": "ACİL",
    "Note": "Not",
    "Paseo is not responding.": "Paseo yanıt vermiyor.",
}


def language():
    """WHODO_LANG, else the choice made with the l key, else the system's language."""
    if "--json" in sys.argv[1:]:  # scripts need words that do not change with the user
        return "en"
    chosen = os.environ.get("WHODO_LANG", "")
    if not chosen:
        try:
            with open(STATE) as f:
                chosen = json.load(f).get("lang") or ""
        except (OSError, ValueError, AttributeError):
            pass
    if not chosen and not MAC:
        chosen = os.environ.get("LC_ALL") or os.environ.get("LC_MESSAGES") or os.environ.get("LANG") or "en"
    if not chosen:
        asked = subprocess.run(["/usr/bin/defaults", "read", "-g", "AppleLanguages"], stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL).stdout.decode("utf-8", "replace")
        chosen = (re.findall(r"[a-z]{2,3}\b", asked) or ["en"])[0]
    return "tr" if chosen.lower().startswith("tr") else "en"


LANG = language()


def tx(text):
    """Interface text in the user's language; the English text is the key."""
    return TURKISH.get(text, text) if LANG == "tr" else text


def separators():
    """(decimal, thousands) from the system's region settings, as in the user's other apps."""
    if not MAC:
        try:
            locale.setlocale(locale.LC_NUMERIC, "")
        except locale.Error:  # a language that is not installed here
            return ".", ","
        here = locale.localeconv()
        locale.setlocale(locale.LC_NUMERIC, "C")
        mark = here["thousands_sep"] or ("," if here["decimal_point"] == "." else " ")
        return here["decimal_point"], " " if mark.isspace() else mark
    try:
        cf = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
        cf.CFLocaleCopyCurrent.restype = cf.CFLocaleGetValue.restype = ctypes.c_void_p
        cf.CFLocaleGetValue.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
        cf.CFStringGetCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_long, ctypes.c_uint32]
        here, found = cf.CFLocaleCopyCurrent(), []
        for name in ("kCFLocaleDecimalSeparator", "kCFLocaleGroupingSeparator"):
            text = ctypes.create_string_buffer(16)
            cf.CFStringGetCString(cf.CFLocaleGetValue(here, ctypes.c_void_p.in_dll(cf, name)), text, 16, 0x08000100)  # UTF-8
            found.append(text.value.decode())
        return found[0] or ".", " " if found[1].isspace() else found[1]
    except (OSError, ValueError, AttributeError):
        return ".", ","


DECIMAL, THOUSANDS = separators()


def localized(number):
    """'1,818.50' the way this computer writes numbers."""
    return number.translate({ord("."): DECIMAL, ord(","): THOUSANDS})


# ---------------------------------------------------------------- configuration

EXAMPLE = """\
# whodo configuration. Everything here is optional; lines starting with # do nothing.
# It teaches whodo the names of jobs that only your own projects have.
#
# match       text to look for in a command line; put several on lines of their own, indented
# name        what to call it on the screen
# about       (load only) one sentence for its details page
# name.tr, about.tr    the same in Turkish

# A job started outside the agents, listed under OTHER LOAD together with everything it starts:
#
# [load.nightly-build]
# match = scripts/nightly-build.sh
# name = Nightly build
# about = Builds every package once a day. The load drops once it is done.

# Another computer whose agents join the screen. `whodo --add-machine me@server` checks it and writes this for you.
# `ssh` is what you type after ssh to get there without a password; ports and keys belong in ~/.ssh/config:
#
# [machine.server]
# ssh = me@server.example.com
# name = server

# A command that waits for its turn, for example behind a lock. While it runs nothing but shells,
# its agent is shown as waiting, with this name:
#
# [wait.test-turn]
# match = scripts/take-turn.sh
#         /flock
# name = Waiting to run tests
"""
KEYS = {"load": ("match", "name", "name.tr", "about", "about.tr"), "wait": ("match", "name", "name.tr"), "machine": ("ssh", "name")}
RULES = {"load": [], "wait": [], "machine": []}  # filled from the configuration file


class ConfigError(Exception):
    pass


def read_config(text=None):
    """Fill RULES from the configuration file, or from this text. A mistake stops the program with its place named; a
    missing file is fine."""
    parser = configparser.ConfigParser(delimiters=("=",), comment_prefixes=("#",), interpolation=None)
    parser.optionxform = str
    try:
        if text is None:
            with open(CONFIG, encoding="utf-8") as f:
                parser.read_file(f)
        else:
            parser.read_string(text)
    except FileNotFoundError:
        return
    except (configparser.Error, OSError, UnicodeDecodeError) as e:
        raise ConfigError(str(e))
    for section in parser.sections():
        kind, _, label = section.partition(".")
        if kind not in KEYS or not label:
            raise ConfigError(tx("[%s]: sections are called [load.something], [wait.something] or [machine.something]") % section)
        values = {key: value.strip() for key, value in parser[section].items()}
        for key in values:
            if key not in KEYS[kind]:
                raise ConfigError(tx("[%s]: unknown setting '%s'; valid ones are %s") % (section, key, ", ".join(KEYS[kind])))
        for key in ("ssh",) if kind == "machine" else ("match", "name"):
            if not values.get(key):
                raise ConfigError(tx("[%s]: '%s' is missing") % (section, key))
        if kind == "machine":
            name = values.get("name") or label
            if values["ssh"].startswith("-") or len(values["ssh"].split()) > 1:
                raise ConfigError(tx("[%s]: '%s' takes one name or address, as in: ssh NAME. Ports and keys belong in ~/.ssh/config") % (section, "ssh"))
            if name in [tx("here")] + [m["name"] for m in RULES[kind]]:
                raise ConfigError(tx("[%s]: another machine is already called '%s'") % (section, name))
            RULES[kind].append(dict(name=name, ssh=values["ssh"]))
            continue
        local = lambda key: LANG != "en" and values.get("%s.%s" % (key, LANG)) or values.get(key, "")
        RULES[kind].append(dict(match=[m.strip() for m in values["match"].splitlines() if m.strip()],
                                name=local("name"), about=local("about")))


def rule_for(kind, args):
    """The first rule of this kind that matches a command line, or None."""
    return next((r for r in RULES[kind] if any(m in args for m in r["match"])), None)


def write_example():
    try:
        os.makedirs(os.path.dirname(CONFIG), exist_ok=True)
        with open(CONFIG, "x", encoding="utf-8") as f:
            f.write(EXAMPLE)
    except FileExistsError:
        print(tx("It exists already and was not changed: %s") % CONFIG)
    except OSError as e:
        print(tx("Could not write %s: %s") % (CONFIG, e.strerror), file=sys.stderr)
        return 1
    else:
        print(tx("Written: %s") % CONFIG)
    return 0


# ---------------------------------------------------------------- collecting

def run(*cmd):
    return subprocess.run(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          timeout=40).stdout.decode("utf-8", "replace")


def plain_args(args):
    """A command line with every way to start omp written as 'omp'; Linux often runs it as 'bun /usr/local/bin/omp'."""
    return re.sub(r"^(\S*/)?(bun(\.exe)? )?(\S*/)?(omp|(?<=/)pi-coding-agent/dist/cli\.js)(?= |$)", "omp", args)


# What only the operating system knows. Both halves define the same functions:
#   processes(known)   ({pid: ppid, cpu, spent, age, reaped, mem, args}, {pid: its children})
#   cpu_ticks()        whole-machine counters since boot: user, system, idle, nice
#   open_files(pids)   (pid, path) pairs
#   agent_ids(pids)    {Paseo agent id: pid}
#   terminals(pids)    {pid: its terminal, like "ttys003" or "pts/3"}
#   memory_free()      percent, or None
#   notify(text)

def processes_mac(known=()):
    """`known`: PIDs of the last round. Their finished children are counted before ps looks, so that a child
    ending in between is missed for one round instead of counted twice."""
    seen = {p: usage(p) for p in known}
    procs, kids = {}, collections.defaultdict(list)
    for line in run("/bin/ps", "-Awwo", "pid=,ppid=,pcpu=,time=,etime=,rss=,args=").splitlines():
        p = line.split(None, 6)
        if len(p) == 7:
            pid, ppid = int(p[0]), int(p[1])
            reaped, memory = seen[pid] if pid in seen else usage(pid)
            procs[pid] = dict(ppid=ppid, cpu=float(p[2]), spent=clock(p[3]), age=clock(p[4]), reaped=reaped,
                              mem=memory or int(p[5]) / 1048576, args=plain_args(p[6]))
            kids[ppid].append(pid)
    return procs, kids


def processes_linux(known=()):
    procs, kids = {}, collections.defaultdict(list)
    tick, page = os.sysconf("SC_CLK_TCK"), os.sysconf("SC_PAGE_SIZE")
    with open("/proc/uptime") as f:
        uptime = float(f.read().split()[0])
    for pid in map(int, filter(str.isdigit, os.listdir("/proc"))):
        try:
            with open("/proc/%d/stat" % pid, encoding="utf-8", errors="replace") as f:
                head, _, rest = f.read().rpartition(")")  # the name before it may hold anything
            with open("/proc/%d/statm" % pid) as f:
                _, resident, shared = map(int, f.read().split()[:3])
            with open("/proc/%d/cmdline" % pid, encoding="utf-8", errors="replace") as f:
                args = " ".join(f.read().replace("\0", " ").split())
        except (OSError, ValueError):  # ended while looking, or hidden from this user
            continue
        v = rest.split()  # proc(5) counts fields from 1; v[0] is its field 3
        ppid, spent, reaped = int(v[1]), (int(v[11]) + int(v[12])) / tick, (int(v[13]) + int(v[14])) / tick
        age = max(0.01, uptime - int(v[19]) / tick)
        args = args or "[%s]%s" % (head.partition("(")[2], " <defunct>" if v[0] == "Z" else "")
        procs[pid] = dict(ppid=ppid, cpu=100 * spent / age, spent=spent, age=age, reaped=reaped,
                          mem=(resident - shared) * page / 2**30, args=plain_args(args))
        kids[ppid].append(pid)
    return procs, kids


def clock(text):
    """Seconds in ps's [days-][hours:]minutes:seconds."""
    days, _, rest = text.rpartition("-")
    total = 0.0
    for part in rest.split(":"):
        total = total * 60 + float(part)
    return total + int(days or 0) * 86400


if MAC:
    libc = ctypes.CDLL(None)
    libc.mach_host_self.restype = ctypes.c_uint
    HOST = libc.mach_host_self()
    timebase = (ctypes.c_uint * 2)()
    libc.mach_timebase_info(timebase)
    SECONDS = timebase[0] / timebase[1] / 1e9  # per mach time unit


def usage(pid):
    """(CPU seconds of its finished children and theirs, GB as Activity Monitor counts them); zeros for other users."""
    info = (ctypes.c_uint64 * 18)()  # rusage_info_v1: a 16-byte uuid, then 16 counters
    if libc.proc_pid_rusage(pid, 1, info):
        return 0.0, 0.0
    # ri_child_user_time + ri_child_system_time, ri_phys_footprint: memory of its own, without what others share
    return (info[12] + info[13]) * SECONDS, info[9] / 2**30


def cpu_ticks_mac():
    ticks, count = (ctypes.c_uint * 4)(), ctypes.c_uint(4)
    libc.host_statistics(ctypes.c_uint(HOST), 3, ticks, ctypes.byref(count))  # 3 = HOST_CPU_LOAD_INFO
    return list(ticks)


def cpu_ticks_linux():
    with open("/proc/stat") as f:
        user, nice, system, idle, iowait, irq, softirq = map(int, f.readline().split()[1:8])
    return [user, system + irq + softirq, idle + iowait, nice]


def open_files_mac(pids):
    pid = None
    for line in run("/usr/sbin/lsof", "-nP", "-Fpn", "-p", ",".join(map(str, pids))).splitlines():
        if line[0] == "p":
            pid = int(line[1:])
        elif line[0] == "n":
            yield pid, line[1:]


def open_files_linux(pids):
    for pid in pids:
        for link in glob.glob("/proc/%d/fd/*" % pid):
            try:
                yield pid, os.readlink(link)
            except OSError:  # closed while looking
                pass


def agent_ids_mac(pids):
    """See agent_ids_linux(). ps shows the environment behind the arguments."""
    listed = {}
    for line in run("/bin/ps", "-Ewwo", "pid=,command=", "-p", ",".join(map(str, pids))).splitlines():
        m = re.match(r"\s*(\d+) .*?\bPASEO_AGENT_ID=\"?(%s)" % UUID.pattern, line)
        if m:
            listed[int(m[1])] = m[2]
    found = {}
    for pid in pids:
        if pid in listed:
            found.setdefault(listed[pid], pid)
    return found


def terminals_mac(pids):
    rows = (line.split() for line in run("/bin/ps", "-o", "pid=,tty=", "-p", ",".join(map(str, pids))).splitlines())
    return {int(row[0]): row[1] for row in rows if len(row) == 2 and "?" not in row[1]}


def terminals_linux(pids):
    found = {}
    for pid in pids:
        try:
            device = os.readlink("/proc/%d/fd/0" % pid)
        except OSError:
            continue
        if device.startswith(("/dev/pts/", "/dev/tty")):
            found[pid] = device[5:]
    return found


def agent_ids_linux(pids):
    """An idle agent may have no session file open, but it carries the id Paseo started it with. What it starts
    inherits the id, so the first of `pids` with an id counts: callers pass the oldest first."""
    found = {}
    for pid in pids:
        try:
            with open("/proc/%d/environ" % pid, "rb") as f:
                m = re.search(rb"(?:^|\0)PASEO_AGENT_ID=([^\0]+)", f.read())
        except OSError:
            continue
        if m:
            found.setdefault(m[1].decode("utf-8", "replace"), pid)
    return found


def memory_free_mac():
    free = re.search(r"(\d+)%", run("/usr/bin/memory_pressure", "-Q"))
    return int(free.group(1)) if free else None


def memory_free_linux():
    with open("/proc/meminfo") as f:
        kb = {line.split(":")[0]: int(line.split()[1]) for line in f}
    return round(100 * kb["MemAvailable"] / kb["MemTotal"])


def notify_mac(text):
    # Not waited for, so a stuck notification cannot hold up the screen.
    subprocess.Popen(["osascript", "-e", "on run a", "-e", "display notification (item 1 of a) with title (item 2 of a)",
                      "-e", "end run", text, tx("My agents")],
                     stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def notify_linux(text):
    if shutil.which("notify-send") and (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
        subprocess.Popen(["notify-send", "--app-name=whodo", "--", text],
                         stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:  # a server: the bell reaches the terminal on the user's side
        os.write(1, b"\a")


processes = processes_mac if MAC else processes_linux
cpu_ticks = cpu_ticks_mac if MAC else cpu_ticks_linux
open_files = open_files_mac if MAC else open_files_linux
agent_ids = agent_ids_mac if MAC else agent_ids_linux
terminals = terminals_mac if MAC else terminals_linux
memory_free = memory_free_mac if MAC else memory_free_linux
notify = notify_mac if MAC else notify_linux


def tree(pid, kids):
    out, stack = [], [pid]
    while stack:
        cur = stack.pop()
        out.append(cur)
        stack.extend(kids.get(cur, ()))
    return out


def session_pids(pids, files=None):
    """{session or agent id: pid}. omp and Codex keep a session's lock or log open, so open files tie a PID to it."""
    if not pids:
        return {}
    found = agent_ids(pids)
    for pid, path in open_files(pids) if files is None else files:
        if "/session-owners/" in path or "/agent/sessions/" in path or "/rollout-" in path:
            m = UUID.findall(path)
            if m:
                found.setdefault(m[0], pid)
    return found


HELD = re.compile(r"(.*/agent/sessions/[^/]+/[^/]*%s)(?:\.jsonl$|/)" % UUID.pattern)


def held_sessions(files):
    """{pid: log of the omp session it is in now}. After a change of session both may be open; the later one counts."""
    logs = collections.defaultdict(set)
    for pid, path in files:
        log, lock = path.startswith(HOME + "/.omp/") and HELD.match(path), re.search(r"/session-owners/(%s)\.lock$" % UUID.pattern, path)
        if log:
            logs[pid].add(log[1] + ".jsonl")
        elif lock:  # an idle omp may hold only this
            logs[pid].update(glob.glob("%s/.omp/agent/sessions/*/*%s.jsonl" % (glob.escape(HOME), lock[1])))
    changed = lambda path: os.path.getmtime(path) if os.path.exists(path) else 0
    latest = {pid: max(paths, key=changed) for pid, paths in logs.items() if paths}
    return {pid: path for pid, path in latest.items() if changed(path)}  # without a first message there is no file yet


def noted_sessions(ttys, procs):
    """The same from omp's own notes: for every terminal it writes down the session that was opened there last."""
    found = {}
    for pid, tty in ttys.items():
        if pid not in procs:
            continue
        notes = []
        for folder in glob.glob(glob.escape(HOME) + "/.omp/agent") + glob.glob(glob.escape(HOME) + "/.omp/profiles/*/agent"):
            try:
                note = "%s/terminal-sessions/%s" % (folder, tty.replace("/", "-"))
                at = os.path.getmtime(note)
                if time.time() - at < procs[pid]["age"] + 5:  # older ones are from an omp that ran there before
                    with open(note, encoding="utf-8") as f:
                        cwd, path = f.read().split("\n")[:2]
                    notes.append((at, os.path.join(cwd, path)))
            except (OSError, ValueError):
                pass
        if notes and UUID.search(os.path.basename(max(notes)[1])):
            found[pid] = max(notes)[1]
    return found


def services():
    try:
        con = sqlite3.connect("file:%s?mode=ro" % DB, uri=True, timeout=3)
        rows = con.execute("select label, pid, owner from units where pid is not null").fetchall()
        con.close()
        return rows
    except sqlite3.Error:
        return []


def words_of(message):
    """The last text block of a message, on one line."""
    content = message.get("content") or []
    texts = [content] if isinstance(content, str) else [c["text"] for c in content if c.get("type") == "text"]
    # Tags like <paseo-message …/> are for the agent, not for a reader.
    # Markdown marks mean nothing in plain text.
    texts = [" ".join(re.sub(r"</?[a-z]+-[a-z-]+[^>]*>|\*\*|`|^#+ ", "", t, flags=re.M).split()) for t in texts]
    texts = [t for t in texts if t]
    return texts[-1][:900] if texts else ""


STAMP = re.compile(r"\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])T([01]\d|2[0-3]):[0-5]\d:[0-5]\d")
LINE_LIMIT = 50_000_000  # bytes; a longer record is not one of these programs'


def stamp(d, key="timestamp"):
    """The time a record carries, if it is one."""
    at = d.get(key)
    return at if isinstance(at, str) and STAMP.match(at) else None


class Log:
    """A growing .jsonl file, read forward: each update hands add() only the lines written since the last."""

    def __init__(self, path):
        self.path, self.inode, self.offset = path, None, 0
        self.used = time.monotonic()  # when somebody asked for it last

    def update(self):
        self.used = time.monotonic()
        st = os.stat(self.path)
        if not stat.S_ISREG(st.st_mode):  # a pipe would never end
            raise OSError("not a file")
        if st.st_ino != self.inode or st.st_size < self.offset:
            self.inode, self.offset = st.st_ino, 0
            self.reset(st.st_size)
        if st.st_size == self.offset:
            return
        with open(self.path, "rb") as f:
            f.seek(self.offset)
            for line in iter(lambda: f.readline(LINE_LIMIT), b""):
                if not line.endswith(b"\n"):
                    if len(line) == LINE_LIMIT:
                        self.offset += len(line)
                        continue
                    break
                self.offset += len(line)
                if self.wants(line):
                    try:
                        self.add(json.loads(line))
                    except (ValueError, TypeError, AttributeError, KeyError):  # not a record this program knows
                        continue


def quarter(at):
    """The quarter of an hour of a UTC time, as text that sorts. Every time zone's midnight begins one."""
    return "%s%02d" % (at[:14], int(at[14:16]) // 15 * 15)


class Ledger:
    """What every session together spent, by quarter of an hour, for the last two days."""

    def __init__(self):
        self.hours, self.seen = collections.Counter(), collections.defaultdict(set)
        self.roll()

    def roll(self):
        """Forget what is over."""
        start = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=2)
        self.since = quarter(start.strftime("%Y-%m-%dT%H:%M"))
        for kept in (self.hours, self.seen):
            for old in [at for at in kept if at < self.since]:
                del kept[old]

    def add(self, key, at, usd):
        if at >= self.since and key not in self.seen[at]:  # a forked session repeats its parent's records
            self.seen[at].add(key)
            self.hours[at] += usd

    def by_hour(self, since):
        """24 sums, by the hour on the user's clock."""
        out = [0.0] * 24
        for at, usd in list(self.hours.items()):
            if at >= since:
                out[moment(at + ":00").astimezone().hour] += usd
        return out


class Costs(Log):
    """What a session spent, by quarter of an hour."""

    def __init__(self, path, ledger):
        super().__init__(path)
        self.ledger = ledger

    def reset(self, size):
        self.hours = collections.Counter()

    def wants(self, line):
        return b'"usage"' in line

    def add(self, d):
        # Side calls (type model_usage) carry their usage at the top level.
        usage = (d.get("message") or {}).get("usage") or d.get("usage") or {}
        when, usd = stamp(d), (usage.get("cost") or {}).get("total") or 0
        if when:
            self.hours[quarter(when)] += usd
            self.ledger.add((d.get("id"), when), quarter(when), usd)


SECRET = re.compile(r"""(?ix)( (?:token|secret|passw(?:or)?d|api[_-]?key|access[_-]?key|authorization) ["']? \s* [=:]\s* ["']? (?:bearer\s+|basic\s+)?
                        | --(?:token|password|secret|api-key)\s+ | \bbearer\s+ ) [^\s"'$][^\s"']{5,}
                        | \b(?:sk-|gh[pousr]_|github_pat_|glpat-|xox[abprs]-|npm_|AKIA)[\w-]{12,}""")


def discreet(text):
    """Text without what looks like a password or a key: the screen and its lists get shared. Never used on what the user allows."""
    return SECRET.sub(lambda m: (m[1] or "") + "•••", text)


EDITED = re.compile(r"^(?:@@\W*:open|\*\*\* (?:Update|Add) File:) (.+)$", re.M)


def files_of(args):
    """The files an edit is about, from the arguments of its tool."""
    found = EDITED.findall(args["input"]) if isinstance(args.get("input"), str) else []
    found += [args[key] for key in ("path", "file_path", "notebook_path") if isinstance(args.get(key), str)]
    return [path.strip() for path in found if "://" not in path]


def plan_of(tasks):
    """(done, all, the one in work) of a to-do list; what was given up does not count."""
    tasks = [t for t in tasks if t.get("status") in ("completed", "done", "in_progress", "pending")]
    now = next((t for t in tasks if t["status"] == "in_progress"), {})
    return (sum(t["status"] in ("completed", "done") for t in tasks), len(tasks),
            str(now.get("content") or now.get("step") or "")) if tasks else None


class Session(Log):
    """What an omp session is doing now, from the end of its log."""

    def reset(self, size):
        self.task = self.asked = self.note = ""
        self.title = self.cwd = self.model = self.thinking = ""
        self.when, self.context = None, 0
        self.steps = collections.deque(maxlen=60)
        self.failed = collections.deque(maxlen=5)
        self.running, self.turn_over = {}, False  # tool calls without a result yet
        self.commands = {}  # the shell commands among them, complete
        self.approvals = set()  # tool calls that wait for the user's permission
        self.plan = None  # see plan_of()
        self.edits, self.touching = {}, {}  # file -> when it was changed; tool call -> the files it is about to change
        self.usd, self.limits, self.limits_at = None, [], None  # where the log itself tells them
        self.error = ""  # why the model's last answer failed
        with open(self.path, "rb") as f:
            for line in iter(lambda: f.readline(LINE_LIMIT), b""):
                if f.tell() > LINE_LIMIT:
                    break
                try:
                    self.task = self.opening(line) or ""
                except (ValueError, TypeError, AttributeError, KeyError):
                    continue
                if self.task:
                    break
            back = TAIL
            while size > back:  # begin with a whole record, and with at least one: the last may be longer than the tail
                f.seek(size - back)
                skipped = len(f.readline(back))
                if skipped < back:
                    self.offset = size - back + skipped
                    break
                back *= 4

    def wants(self, line):
        return True

    def opening(self, line):
        """The user's words if this line has the first ones. Until then, what the log says about the session itself."""
        if b'"role":"user"' in line:
            return words_of(json.loads(line).get("message") or {})
        if len(line) < 4000:
            self.about(json.loads(line))

    def about(self, d):
        kind = d.get("type")
        if kind in ("title", "title_change"):
            self.title = d.get("title") or self.title
        elif kind == "session":
            self.cwd = d.get("cwd") or ""
        elif kind == "model_change":
            self.model = d.get("model") or self.model
        elif kind == "thinking_level_change":
            self.thinking = d.get("thinkingLevel") or ""

    def changed(self, call, when):
        """A tool call went well: the files it was about are changed now."""
        for path in self.touching.pop(call, ()):
            self.edits[os.path.join(self.cwd, os.path.expanduser(path))] = when

    def add(self, d):
        self.when = stamp(d) or self.when
        self.about(d)
        kind, data = d.get("customType"), d.get("data") or {}
        if kind == "tool_execution_start":
            a = data.get("args") or {}
            detail = a.get("i") or a.get("title") or a.get("command") or a.get("path") or ""
            step = (stamp(d), data.get("toolName") or "", discreet(" ".join(str(detail).split())[:400]))
            self.steps.append(step)
            self.running[data.get("toolCallId")] = step
        elif kind == "tool_approval_requested":
            self.approvals.add(data.get("toolCallId"))
        elif kind == "tool_approval_resolved":
            self.approvals.discard(data.get("toolCallId"))
        elif kind == "async-notify":
            self.turn_over = False
        msg = d.get("message") or {}
        role = msg.get("role")
        if role == "toolResult":
            self.failed.append(bool(msg.get("isError")))
            if not msg.get("isError"):
                self.changed(msg.get("toolCallId"), self.when)
                if msg.get("toolName") == "todo":
                    self.plan = plan_of([t for phase in (msg.get("details") or {}).get("phases") or [] for t in phase["tasks"]])
            self.running.pop(msg.get("toolCallId"), None)
            self.commands.pop(msg.get("toolCallId"), None)
            self.approvals.discard(msg.get("toolCallId"))
            self.turn_over = False
        elif role == "user":
            self.asked, self.turn_over, self.error = words_of(msg) or self.asked, False, ""
            self.task = self.task or self.asked  # whodo may have known the session before its first message
        elif role == "assistant":
            self.running.clear()
            calls = [c for c in msg.get("content") or [] if isinstance(c, dict) and c.get("type") == "toolCall"]
            self.commands = {c.get("id"): str(c["arguments"]["command"]) for c in calls
                             if isinstance(c.get("arguments"), dict) and c["arguments"].get("command")}
            self.touching = {c.get("id"): files_of(c["arguments"]) for c in calls
                             if c.get("name") in ("edit", "write", "ast_edit") and isinstance(c.get("arguments"), dict)}
            self.approvals.clear()
            self.turn_over = msg.get("stopReason") in ("stop", "aborted")
            self.error = " ".join(str(msg.get("errorMessage") or "?").split())[:300] if msg.get("stopReason") == "error" else ""
            self.context = (msg.get("usage") or {}).get("totalTokens") or self.context
            self.model = msg.get("model") or self.model
            self.note = words_of(msg) or self.note


# Claude Code's tools by omp's names, which action() knows; others keep their own.
CLAUDE_TOOLS = dict(Bash="bash", Edit="edit", MultiEdit="edit", NotebookEdit="edit", Write="write", Read="read", Grep="grep", Glob="glob",
                    Task="task", Agent="task", WebSearch="web_search", WebFetch="web_search", TodoWrite="todo", AskUserQuestion="ask",
                    ExitPlanMode="ask")


class ClaudeSession(Session):
    """The same from a log of Claude Code."""

    def opening(self, line):
        if b'"type":"user"' in line:
            d = json.loads(line)
            self.cwd = d.get("cwd") or self.cwd
            return "" if d.get("isMeta") or d.get("isSidechain") else words_of(d["message"])

    def add(self, d):
        if d.get("isSidechain"):
            return
        self.when = stamp(d) or self.when
        self.cwd = d.get("cwd") or self.cwd
        self.usd = d.get("totalCostUSD") or self.usd
        msg = d.get("message") or {}
        parts = [c for c in msg.get("content") or [] if isinstance(c, dict)]
        if d.get("type") == "user":
            results = [c for c in parts if c.get("type") == "tool_result"]
            for c in results:
                self.failed.append(bool(c.get("is_error")))
                if not c.get("is_error"):
                    self.changed(c.get("tool_use_id"), self.when)
                self.running.pop(c.get("tool_use_id"), None)
                self.commands.pop(c.get("tool_use_id"), None)
            text = words_of(msg)
            if text.startswith("[Request interrupted"):
                self.running.clear()
                self.turn_over = True
            elif results or text and not d.get("isMeta"):
                self.asked, self.turn_over = self.asked if results else text, False
                self.task = self.task or self.asked
        elif d.get("type") == "assistant":
            for c in parts:
                if c.get("type") == "tool_use":
                    a, tool = c.get("input") or {}, CLAUDE_TOOLS.get(c["name"], c["name"])
                    detail = next((a[k] for k in ("command", "file_path", "notebook_path", "pattern", "query", "url", "description") if a.get(k)), "")
                    step = (self.when, tool, discreet(" ".join(str(detail).split())[:400]))
                    self.steps.append(step)
                    self.running[c.get("id")] = step
                    if tool == "bash":
                        self.commands[c.get("id")] = str(detail)
                    elif tool in ("edit", "write"):
                        self.touching[c.get("id")] = files_of(a)
                    elif tool == "todo":
                        self.plan = plan_of(a.get("todos") or [])
            use = msg.get("usage") or {}
            self.context = sum(use.get(k) or 0 for k in ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens")) or self.context
            self.model = msg.get("model") or self.model
            self.note = words_of(msg) or self.note
            self.turn_over = msg.get("stop_reason") in ("end_turn", "stop_sequence")


class CodexSession(Session):
    """The same from a log of Codex. Newer ones list what was done as items, older ones only the calls themselves."""

    def reset(self, size):
        self.itemized = False
        super().reset(size)

    def opening(self, line):
        d = json.loads(line) if len(line) < TAIL else {}
        p = d.get("payload") or {}
        if d.get("type") == "session_meta":
            self.cwd = p.get("cwd") or ""
        item = p.get("item") if p.get("type") == "item_completed" else p if p.get("role") == "user" else None
        if item and (item.get("type") == "UserMessage" or item.get("role") == "user"):
            return self.words(item)

    @staticmethod
    def words(item):
        text = words_of(dict(content=[dict(type="text", text=c["text"]) for c in item.get("content") or [] if c.get("text")]))
        return "" if text.startswith(("<", "# AGENTS.md")) else text  # what Codex tells itself in the user's name

    def step(self, tool, detail):
        self.steps.append((self.when, tool, discreet(" ".join(str(detail).split())[:400])))

    def add(self, d):
        self.when = stamp(d) or self.when
        p = d.get("payload") or {}
        kind = p.get("type")
        if d.get("type") == "turn_context":
            self.model = p.get("model") or self.model
        elif kind == "task_started":
            self.running.clear()
            self.turn_over = False
        elif kind in ("task_complete", "turn_aborted"):
            self.running.clear()
            self.turn_over = True
            self.note = words_of(dict(content=p.get("last_agent_message") or "")) or self.note
        elif kind == "token_count":
            self.context = ((p.get("info") or {}).get("last_token_usage") or {}).get("total_tokens") or self.context
            limits = p.get("rate_limits") or {}
            windows = [dict(key=60 * w["window_minutes"], tier="", used=w["used_percent"], resets=w.get("resets_at") or 0)
                       for w in (limits.get("primary"), limits.get("secondary"))
                       if w and w.get("window_minutes") and isinstance(w.get("used_percent"), (int, float))]
            if windows and limits.get("limit_id") in (None, "codex"):
                self.limits_at = self.when
                self.limits = [dict(name="Codex", accounts=[dict(name="", plan=str(limits.get("plan_type") or ""), windows=windows)])]
        elif kind == "item_completed":
            self.item(p.get("item") or {})
        elif kind in ("function_call", "custom_tool_call", "local_shell_call"):
            self.call(p)
        elif kind in ("function_call_output", "custom_tool_call_output"):
            self.running.pop(p.get("call_id"), None)
            self.commands.pop(p.get("call_id"), None)
            if not self.itemized and re.search(r'"exit_code\\?":\s*0\b|\bSuccess\b', str(p.get("output"))):  # later logs list the changes as items
                self.changed(p.get("call_id"), self.when)
        elif kind == "message" and not self.itemized and p.get("role") in ("user", "assistant"):
            text = self.words(p)
            if p["role"] == "user":
                self.asked = text or self.asked
                self.task = self.task or self.asked
            else:
                self.note = text or self.note

    def call(self, p):
        text = p.get("input") or p.get("arguments") or ""
        name, tool, detail = p.get("name") or "shell", None, ""
        command = re.search(r'"?\b(?:cmd|command)"?\s*:\s*(?:\[[^\]]*,\s*)?"((?:[^"\\]|\\.)*)"', text)
        if command:
            tool = "bash"
            try:
                detail = json.loads('"%s"' % command[1])
            except ValueError:
                detail = command[1]
            if p.get("arguments"):  # plain JSON holds one whole command; what a script runs is only known in part
                args = json.loads(text)
                whole = args.get("command") or args.get("cmd")
                detail = shlex.join(whole) if isinstance(whole, list) else str(whole or detail)
                if whole:
                    self.commands[p.get("call_id")] = detail
        elif "*** Begin Patch" in text:
            patch = text.replace("\\n", "\n")
            tool, files = "edit", files_of(dict(input=patch))
            detail = " ".join(files)
            self.touching[p.get("call_id")] = files
        elif name == "update_plan":
            tool = "todo"
            self.plan = plan_of(json.loads(text).get("plan") or [])
        elif "request_user_input" in name + text and "_async" not in name + text:
            tool = "ask"
        elif "web" in name or "web__" in text:
            tool = "web_search"
        else:
            tool = "bash" if name in ("exec", "shell", "exec_command", "write_stdin") else name
        self.running[p.get("call_id")] = (self.when, tool, discreet(" ".join(detail.split())[:400]))
        if not self.itemized:
            self.step(tool, detail)

    def item(self, item):
        self.itemized, kind = True, item.get("type")
        if kind == "UserMessage":
            self.asked = self.words(item) or self.asked
            self.task = self.task or self.asked
        elif kind == "AgentMessage":
            self.note = self.words(item) or self.note
        elif kind == "CommandExecution":
            command = item.get("command") or ""
            self.step("bash", command[-1] if isinstance(command, list) and command else command)
            self.failed.append(bool(item.get("exit_code")))
        elif kind == "FileChange":
            files = list(item.get("changes") or {})
            self.step("edit", " ".join(files))
            for path in files:
                self.edits[os.path.join(self.cwd, path)] = self.when
        elif kind == "McpToolCall":
            self.step(str(item.get("tool") or ""), "")
        elif kind == "Extension":
            self.step("web_search" if "web" in str(item.get("kind")) else str(item.get("kind") or ""), item.get("query") or "")


CUT = re.compile(r"\[…(\d+)ch elided…\]")


def uncut(text, commands):
    """(text, is it complete) of a permission request. omp cuts what it asks after 2000 characters, but its log has
    the whole command: the one that begins the same and is longer by what the mark says."""
    mark = CUT.search(text)
    if not mark:
        return text, True
    head, size = text[:mark.start()], lambda t: len(t.encode("utf-16-le", "surrogatepass")) // 2  # as JavaScript counts
    whole = {c for c in commands if c.startswith(head) and size(c) - size(head) == int(mark[1])}
    rest = text[mark.end():]
    return (whole.pop() + rest, True) if head and len(whole) == 1 and not CUT.search(rest) else (text, False)


def unsaid(tool, session):
    """(text, can it be all) of a permission request that Paseo names only by its tool. It can be if the log has a
    single call that may be meant, and that is a command; what an edit would write is not shown. Collector.told() decides."""
    calls = [(call, step) for call, step in (session.running if session else {}).items() if step[1] == CLAUDE_TOOLS.get(tool, tool)]
    if len(calls) != 1:
        return tool, False
    call, (_, _, detail) = calls[0]
    return (session.commands[call], True) if session.commands.get(call) else ("%s %s" % (tool, detail), False)


def child_logs(base):
    """Logs of a session's subagents and theirs; `base` is the session's folder."""
    try:
        names = os.listdir(base)
    except OSError:  # no subagents, or just removed
        return []
    logs = []
    for name in names:
        if name.endswith(".jsonl") and name != "changes.jsonl":
            path = os.path.join(base, name)
            logs += [path] + child_logs(path[:-6])
    return logs


def at_work(path):
    """True while a subagent's turn is open: its log does not end with a final answer or an exit."""
    try:
        st = os.stat(path)
        if time.time() - st.st_mtime > 1800 or not stat.S_ISREG(st.st_mode):
            return False
        with open(path, "rb") as f:
            f.seek(max(0, os.path.getsize(path) - 65536))
            lines = f.read().split(b"\n")
    except OSError:
        return False
    for line in reversed(lines):
        try:
            d = json.loads(line)
        except ValueError:
            continue
        if d.get("customType") == "session_exit":
            return False
        if d.get("message"):
            return (d["message"].get("stopReason") or d["message"].get("stop_reason")) not in ("stop", "aborted", "end_turn")
    return True


PROVIDERS = {"anthropic": "Claude", "openai-codex": "Codex"}


def limits_of(report, now):
    """[dict(name, accounts)] from omp's usage report. An account has windows: dict(key, tier, used, resets), where
    key is the length in seconds. Balances and other limits without a share or a length are left out."""
    found = {}
    for r in report.get("reports") or []:
        windows = []
        for limit in r.get("limits") or []:
            window, used = limit.get("window") or {}, (limit.get("amount") or {}).get("usedFraction")
            if used is None or not window.get("durationMs"):
                continue
            resets = (window.get("resetsAt") or 0) / 1000
            windows.append(dict(key=window["durationMs"] // 1000, tier=(limit.get("scope") or {}).get("tier") or "",
                                used=0 if 0 < resets <= now else 100 * used, resets=resets))
        if windows:
            facts = r.get("metadata") or {}
            name = PROVIDERS.get(r["provider"]) or r["provider"].replace("-", " ").title()
            found.setdefault(name, []).append(dict(name=str(facts.get("email") or facts.get("accountId") or "").partition("@")[0],
                                                   plan=str(facts.get("subscriptionPlan") or facts.get("planType") or ""), windows=windows))
    known = list(PROVIDERS.values())
    return [dict(name=name, accounts=found[name]) for name in sorted(found, key=lambda n: (known.index(n) if n in known else len(known), n))]


def used_together(provider):
    """[(key, tier, percent used of all accounts together, next time one of the fullest renews)], short windows first."""
    kinds = sorted({(w["key"], w["tier"]) for a in provider["accounts"] for w in a["windows"]})
    out = []
    for kind in kinds:
        same = [w for a in provider["accounts"] for w in a["windows"] if (w["key"], w["tier"]) == kind]
        full = [w["resets"] for w in same if w["resets"] and w["used"] >= 90]
        out.append(kind + (sum(min(100, w["used"]) for w in same) / len(same), min(full) if full else 0))
    return out


def span(seconds):
    """'5 h', '7 d': the length of a limit's window."""
    return tx("%d d") % (seconds // 86400) if seconds >= 86400 else tx("%d h") % (seconds // 3600)


class Closed(RuntimeError):
    """Paseo is not running: the user's choice, not a fault."""


def server_id():
    """What Paseo calls this computer in its links, or nothing."""
    try:
        with open(PASEO + "/server-id") as f:
            return f.read(200).strip()
    except (OSError, ValueError):
        return ""


class Collector:
    def __init__(self):
        self.pool = ThreadPoolExecutor(3)
        self.limits, self.asking, self.asked = [], None, 0  # subscriptions, the running question about them, when it began
        self.listed, self.listed_at, self.known_files = ([], ""), None, set()  # see listing()
        self.alive = {}  # key of self.history -> when it was needed last
        self.asked_at, self.absent = 0, {}  # when Paseo last told all requests; request -> when it surely was not there yet
        self.meta, self.sessions, self.costs = {}, {}, {}
        self.history = collections.defaultdict(lambda: collections.deque(maxlen=240))
        self.owners, self.known, self.owners_at = {}, set(), 0
        self.held, self.ttys = {}, {}  # see held_sessions(); pid -> terminal
        self.paths = {}  # session id -> (log or None, when it was looked for), for those that Paseo knows only by id
        self.guessed = {}  # permission request -> (what the log says it is about, since when)
        self.questions_at, self.questions_known = 0, {}  # when questions() was asked last, and the answer
        self.costed = 0  # reading old logs takes a moment: 0 skips costs, 1 has the listed agents', 2 the whole day's
        self.ledger, self.scanned = Ledger(), None
        self.before = None  # (time, ticks, processes) of the last round
        self.owed = {}  # pid -> seconds shown for ended children that the parent's counter has not collected yet

    def measure(self, procs):
        """Set each process's CPU to its real use since the last round; return the machine's, in percent.

        Both come from counters over the same interval, so the rows add up to the total.
        """
        now, ticks = time.monotonic(), cpu_ticks()
        before, self.before = self.before, (now, ticks, procs)
        if not before:  # nothing to compare with yet: ps's own recent average
            return min(100, sum(v["cpu"] for v in procs.values()) / CORES)
        # What a parent collected from a child that ended, less what earlier rounds showed for that child.
        # When a whole chain ended, its time arrives at the nearest ancestor still alive.
        shown = collections.Counter()
        for p, v in before[2].items():
            if p not in procs:
                up = v["ppid"]
                while up not in procs and up in before[2]:
                    up = before[2][up]["ppid"]
                shown[up] += v["spent"] + v["reaped"]
        owed, self.owed = self.owed, {}
        for p, v in procs.items():
            old = before[2].get(p)
            if not old or old["spent"] > v["spent"]:  # new, or its number was reused
                old = dict(spent=0, reaped=0)
            extra = v["reaped"] - old["reaped"] - shown[p] - owed.get(p, 0)
            if extra < 0 and shown[p]:
                self.owed[p] = min(-extra, shown[p])
            v["cpu"] = 100 * (v["spent"] - old["spent"] + max(0, extra)) / (now - before[0])
        spent = [(a - b) % 2**32 for a, b in zip(ticks, before[1])]  # the Mac's counters start over at 2**32
        spent = [s if s < 2**31 else 0 for s in spent]  # Linux's idle time can step back a little
        return 100 * (1 - spent[2] / max(1, sum(spent)))

    def owner_pids(self, procs):
        agents = {p for p, v in procs.items() if re.match(r"omp(?! __omp)\b|(\S*/)?(claude|codex)(\s|$)|\S*node\S* \S*(claude|codex)\S*(\s|$)", v["args"])}
        if agents - self.known or time.monotonic() - self.owners_at > 30:
            oldest_first = sorted(agents, key=lambda p: -procs[p]["age"])
            files = list(open_files(oldest_first)) if oldest_first else []
            self.owners, self.held = session_pids(oldest_first, files), held_sessions(files)
            self.ttys = terminals([p for p in oldest_first if procs[p]["args"].startswith("omp")]) if oldest_first else {}
            self.known, self.owners_at = agents, time.monotonic()
        return self.owners

    def listing(self):
        """(Paseo's agents, why there are none: "", "closed" or "missing"). The paseo command costs a third of a second
        of processor time, so in between, its files tell what each agent does and whether there is a new one."""
        files = set()
        for folder in glob.glob(glob.escape(PASEO) + "/agents/*/"):
            try:
                files.update(os.listdir(folder))
            except OSError:
                pass
        if self.listed_at is None or files - self.known_files or time.monotonic() - self.listed_at > (4 if self.listed[1] else 10):
            self.listed_at, self.known_files = time.monotonic(), files  # first: a wish to look again may come meanwhile
            try:
                self.listed = self.ask_listing()
            except Exception:
                self.listed_at = None
                raise
            return self.listed
        rows = []
        for a in self.listed[0]:
            meta = self.agent_meta(a["id"])
            status = meta.get("lastStatus") or a["status"]
            if status != "closed" and not meta.get("archivedAt"):
                rows.append(dict(a, status=status))
        return rows, self.listed[1]

    def ask_listing(self):
        try:
            done = subprocess.run(["paseo", "ls", "--json"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=40)
        except FileNotFoundError:
            return [], "missing"
        if done.returncode:
            if b"DAEMON_NOT_RUNNING" in done.stderr + done.stdout:
                return [], "closed"
            raise RuntimeError("paseo ls")
        return [a for a in json.loads(done.stdout) if a["status"] != "closed"], ""

    def session(self, provider, handle):
        """The log of a session, read up to now, and those of its subagents; None and nothing if it cannot be read."""
        kind, path = Session, handle
        if not handle.endswith(".jsonl"):
            kind, pattern = {"claude": (ClaudeSession, "%s/projects/*/%s.jsonl" % (glob.escape(CLAUDE), handle)),
                             "codex": (CodexSession, "%s/sessions/*/*/*/rollout-*%s.jsonl" % (glob.escape(CODEX), handle))}.get(provider, (None, ""))
            if not kind or not UUID.fullmatch(handle):
                return None, []
            path, looked = self.paths.get(handle, (None, 0))
            if not path and (not looked or time.monotonic() - looked > 10):
                path = next(iter(glob.glob(pattern)), None)
                self.paths[handle] = path, time.monotonic()
            if not path:
                return None, []
        s = self.log(kind, self.sessions, path)
        if not s:
            self.paths.pop(handle, None)  # it may have moved
            return None, []
        return s, child_logs(path[:-6] + ("/subagents" if kind is ClaudeSession else ""))

    def terminals(self, procs, sessions):
        """omp sessions that run without Paseo, in a terminal or an editor, as rows like Paseo's. `sessions`: ids it knows."""
        rows, held = [], {**self.held, **noted_sessions(self.ttys, procs)}
        for pid, path in sorted(held.items(), key=lambda row: -procs[row[0]]["age"] if row[0] in procs else 0):
            sid = UUID.findall(os.path.basename(path))[-1]
            if pid in procs and sid not in sessions and not re.search(r"--extension \S*paseo", procs[pid]["args"]):
                s, _ = self.session("omp", path)
                if s and s.task:
                    rows.append(dict(id=sid, shortId=sid[-7:], status="running", name=s.title or clip(s.task, 57), cwd=s.cwd or HOME,
                                     provider=s.model, thinking=s.thinking or "?", pid=pid, path=path))
        return rows

    def agent_meta(self, agent_id):
        path = self.meta.get(agent_id)
        if not path:
            path = next(iter(glob.glob("%s/agents/*/%s.json" % (glob.escape(PASEO), agent_id))), None)
            if not path:
                return {}
            self.meta[agent_id] = path
        try:
            with open(path) as f:
                return json.load(f)
        except (OSError, ValueError):  # being rewritten; the next round has it
            return {}

    def log(self, kind, kept, path):
        s = kept.get(path) or kept.setdefault(path, kind(path))
        try:
            s.update()
        except OSError:
            return None
        return s

    def spent(self, paths, since):
        """(all, since that quarter of an hour) in dollars."""
        logs = [c for c in (self.log(lambda p: Costs(p, self.ledger), self.costs, p) for p in paths) if c]
        return (sum(sum(c.hours.values()) for c in logs),
                sum(usd for c in logs for hour, usd in c.hours.items() if hour >= since))

    def spent_by_all(self, midnight, since):
        """Dollars of every omp session on this computer since then; once a minute it also reads the unlisted ones."""
        if self.scanned is None or time.monotonic() - self.scanned > 60:
            self.scanned = time.monotonic()
            for folder in glob.glob(HOME + "/.omp/agent/sessions/*/") + glob.glob(HOME + "/.omp/profiles/*/agent/sessions/*/"):
                try:
                    paths = []
                    for e in os.scandir(folder):
                        if e.name.endswith(".jsonl") and e.stat().st_mtime >= midnight:
                            paths += [e.path] + child_logs(e.path[:-6])
                        elif e.is_dir() and e.stat().st_mtime >= midnight - 172800:  # a subagent may work on while its parent rests
                            paths += [p for p in child_logs(e.path) if os.path.getmtime(p) >= midnight]
                except OSError:  # removed while looking
                    continue
                self.spent(dict.fromkeys(paths), since)
            self.tidy_up()
        return sum(usd for hour, usd in self.ledger.hours.items() if hour >= since)

    def tidy_up(self):
        """Forget what nobody asked for in a while, so that weeks of running do not add up."""
        now = time.monotonic()
        self.ledger.roll()
        for kept in (self.sessions, self.costs):
            for path in [path for path, log in kept.items() if now - log.used > 900]:
                del kept[path]
        for key in [key for key in self.history if now - self.alive.setdefault(key, now) > 900]:
            del self.history[key], self.alive[key]
        for request in [r for r, (_, since) in self.guessed.items() if now - since > 86400]:
            del self.guessed[request]

    def past(self, key, value):
        """The latest loads of an agent or another program, with this one."""
        self.alive[key] = time.monotonic()
        self.history[key].append(value)
        return list(self.history[key])

    def ask_limits(self):
        """Keep self.limits fresh without waiting for it. omp answers from its own cache and asks the providers rarely."""
        if self.asking and self.asking.done():
            try:
                self.limits = limits_of(json.loads(self.asking.result() or "{}"), time.time())
            except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.TimeoutExpired):
                pass  # no omp here, or a report this program does not know
            self.asking = None
        if not self.asking and (not self.asked or time.monotonic() - self.asked > 120):
            self.asked = time.monotonic()
            # --redact: account names never get here in full.
            self.asking = self.pool.submit(run, "omp", "usage", "--json", "--redact", "--no-extensions")
        return self.limits

    def told(self, asks, session):
        """Fill in the texts of an agent's requests. One that Paseo names only by its tool may be allowed here if it is
        the only one, and if the log, read again after Paseo was asked, points to the same single command for a while:
        a call that is not written down yet must not be mistaken for one that already runs. One that ran before, while
        nothing was asked, is not the one either."""
        read = bool(session)
        if any(not ask["text"] for ask in asks) and session:
            try:
                session.update()
            except OSError:
                read = False
        for ask in asks:
            if ask["text"]:
                ask["text"], ask["complete"] = uncut(ask["text"], session.commands.values() if session else ())
                continue
            ask["text"], single = unsaid(ask["tool"], session)
            before, since = self.guessed.get(ask["id"], (None, 0))
            if before != ask["text"]:
                since = time.monotonic()
                self.guessed[ask["id"]] = ask["text"], since
            began = [step[0] for step in session.running.values() if step[1] == CLAUDE_TOOLS.get(ask["tool"], ask["tool"])] if single else []
            ask["complete"] = (read and single and len(asks) == 1 and time.monotonic() - since >= 1.5
                               and bool(began[0]) and moment(began[0]).timestamp() > self.absent.get(ask["id"], 0) - 2)
        return asks

    def questions(self):
        """agent id -> what it asks the user, in Paseo's words: a list of dict(id, tool, text), oldest first."""
        found, asked = collections.defaultdict(list), time.time()
        try:
            for p in json.loads(run("paseo", "permit", "ls", "--json")):
                text = re.sub(r"^Command: ", "", str(p.get("description") or ""))
                found[p["agentId"]].append(dict(id=p["id"], tool=str(p.get("name") or ""), text="" if text == "-" else text))
            self.absent = {r["id"]: self.absent.get(r["id"], self.asked_at) for asks in found.values() for r in asks}
            self.asked_at = asked
        except (ValueError, KeyError, TypeError, AttributeError, subprocess.TimeoutExpired):  # the state still shows without the words
            pass
        self.questions_at, self.questions_known = time.monotonic(), found
        return found

    def snapshot(self):
        listing = self.pool.submit(self.listing)
        memory = self.pool.submit(memory_free)
        procs, kids = processes(self.before[2] if self.before else ())
        total = self.measure(procs)
        owners, units = self.owner_pids(procs), services()
        listing, off = listing.result()
        metas = {a["id"]: self.agent_meta(a["id"]) for a in listing}
        rows = listing + self.terminals(procs, {(meta.get("runtimeInfo") or {}).get("sessionId") for meta in metas.values()})
        omp = os.path.isdir(HOME + "/.omp/agent")
        if off and not rows and (off == "closed" or not omp):
            raise Closed() if off == "closed" else FileNotFoundError("paseo, omp")
        server = server_id()
        midnight = datetime.datetime.now().replace(hour=0, minute=0, second=0, microsecond=0).astimezone(datetime.timezone.utc)
        today = quarter(midnight.strftime("%Y-%m-%dT%H:%M"))
        taken, agents, questions, edits, limits = set(), [], None, collections.defaultdict(dict), []
        for a in rows:
            alone = "pid" in a  # an omp without Paseo
            if alone and a["pid"] in taken:  # another agent started it, so it is one of that one's jobs
                continue
            meta = metas.get(a["id"]) or {}
            sid = a["id"] if alone else (meta.get("runtimeInfo") or {}).get("sessionId")
            pid = a["pid"] if alone else owners.get(a["id"]) or owners.get(sid)
            started = [p for p in tree(pid, kids) if p in procs] if pid else []
            svc = [(l, p) for l, p, o in units if p in procs and sid and o and sid in o]
            own = list(dict.fromkeys(started + [c for _, p in svc for c in tree(p, kids) if c in procs]))
            taken.update(own)
            use = collections.Counter()
            for p in own:
                n = tool_name(procs[p]["args"])
                if n:
                    use[n] += procs[p]["cpu"]
            provider = "omp" if alone else str(meta.get("provider") or a["provider"].partition("/")[0])
            s, children = self.session(provider, a["path"] if alone else str((meta.get("persistence") or {}).get("nativeHandle") or ""))
            subs = [os.path.basename(c)[:-6] for c in children if at_work(c)]
            cpu = sum(procs[p]["cpu"] for p in own) / CORES
            tools = [n for n, _ in use.most_common(3)]
            # Without a readable log Paseo still knows when a finished agent was last at work.
            when = s.when if s else stamp(meta, "lastActivityAt") if a["status"] == "idle" else None
            quiet = seconds_since(when) if s or when else 0
            history = self.past(a["id"], cpu)
            attention, status = meta.get("attentionReason") if meta.get("requiresAttention") else None, a["status"]
            if alone and s.turn_over and not subs:  # its prompt is free again
                attention, status = "reply", "idle"
            elif alone and s.error and quiet > 30:  # omp has given up trying again
                status = "error"
            elif type(s) is not Session and status == "running" and not attention and (not s or s.running and quiet >= 3):
                # Only omp's log tells a tool that runs from one that waits for permission, so Paseo is asked, but not all the time.
                if questions is None:
                    questions = self.questions() if time.monotonic() - self.questions_at > 6 or not self.questions_at else self.questions_known
                attention = "permission" if questions.get(a["id"]) else None
            group, text, stuck = doing(
                status, attention, s, tools, sum(list(history)[-3:]) / min(3, len(history)), quiet,
                queued(own, procs, kids), subs, any(not helper(procs[p]["args"]) for p in started if p != pid))
            usd = day = subs_usd = None
            if type(s) is not Session:  # their logs have no prices; Paseo or the log's end may know the sum
                cost = next((str(m.get("value")) for m in meta.get("sessionMetrics") or [] if m.get("label") == "Cost"), "")
                usd = float(re.sub(r"[$,]", "", cost)) if re.match(r"\$[\d,.]*\d$", cost) else s.usd if s else None
            elif self.costed:
                (usd, day), (subs_usd, subs_day) = self.spent([s.path], today), self.spent(children, today)
                usd, day = usd + subs_usd, day + subs_day
            if s and s.limits and (not limits or (s.limits_at or "") > limits[0]):
                limits = [s.limits_at or "", s.limits]
            if group == "needs" and questions is None and not alone:
                questions = self.questions()
            asks = [dict(ask) for ask in (questions or {}).get(a["id"], [])]  # copies: the answer may be used again next round
            if alone and group == "needs":
                asks = [dict(id="", tool="", text=s.commands[c]) for c in s.approvals if s.commands.get(c)]
            asks = self.told(asks, s)
            project, name = title(a["name"], (a.get("labels") or {}).get("project") or os.path.basename(a["cwd"]))
            name = discreet(name)  # it may be the first words of a message
            agents.append(dict(
                id=a["shortId"], full=a["id"], server=server, alone=alone, pid=pid, name=name, project=project, group=group, doing=text, stuck=stuck,
                new=group == "idle" and attention == "finished",  # its result was not opened in Paseo yet
                question=discreet(" ".join(asks[0]["text"].split())) + (" (+%d)" % (len(asks) - 1) if len(asks) > 1 else "") if asks else "",
                # A question ("OMP ask", "AskUserQuestion") wants more than yes or no.
                requests=[] if alone else [r for r in asks if not re.search(r"(?i)\bask", r["tool"])], ended=when,
                failing=status == "running" and bool(s) and sum(s.failed) >= 3, plan=s.plan if s else None,
                priced=usd is not None or type(s) is Session,
                jobs=jobs(own, procs), task=s.task if s else "", asked=s.asked if s else "",
                model=a["provider"].split("/")[-1], thinking=a["thinking"], found=bool(pid), cpu=cpu,
                history=history, mem=sum(procs[p]["mem"] for p in own), tools=tools,
                services=[l for l, _ in svc], steps=list(s.steps) if s else [], note=(s.error or s.note) if s else "",
                quiet=quiet, context=s.context if s else 0, usd=usd, today=day, subs_usd=subs_usd, subagents=subs,
                subs_total=len(children)))
            if s and group != "idle":
                for path, changed in s.edits.items():
                    if seconds_since(changed) < 1800:
                        edits[path][a["id"]] = name
        for a in agents:
            a["shared"] = [(os.path.basename(path), sorted(name for i, name in names.items() if i != a["full"]))
                           for path, names in sorted(edits.items()) if a["full"] in names and len(names) > 1]
        rest = collections.defaultdict(list)
        for p, v in procs.items():
            if p not in taken:
                rest[other_name(v, procs)].append(p)
        share = {n: sum(procs[p]["cpu"] for p in ps) / CORES for n, ps in rest.items()}
        big = sorted((n for n in rest if share[n] >= 2), key=lambda n: -share[n])[:6]
        small = total - sum(a["cpu"] for a in agents) - sum(share[n] for n in big)
        others = [self.other(n, share[n], rest[n], procs) for n in big]
        if small >= 1:
            others.append(self.other(tx("Kernel and small jobs"), small,
                                     [p for n in rest if n not in big for p in rest[n]], procs))
        if limits:  # Codex wrote them down when it was used last; what has been reset since is free again
            limits = [dict(p, accounts=[dict(a, windows=[dict(w, used=0 if 0 < w["resets"] <= time.time() else w["used"]) for w in a["windows"]])
                                        for a in p["accounts"]]) for p in limits[1]]
        return dict(time=time.strftime("%H:%M:%S"), cpu=total, history=self.past("total", total), limits=self.ask_limits() or limits,
                    omp=omp, off=off if listing or off == "closed" else "",
                    shared=[(path, sorted(names.values())) for path, names in sorted(edits.items()) if len(names) > 1],
                    today=self.spent_by_all(midnight.timestamp(), today) if self.costed > 1 else None,
                    hourly=self.ledger.by_hour(today) if self.costed > 1 else [],
                    mem_free=memory.result(), disk_free=shutil.disk_usage(HOME).free / 1e9,
                    disk_total=shutil.disk_usage(HOME).total / 1e9, agents=agents, others=others)

    def other(self, name, cpu, pids, procs):
        history = self.past("other " + name, cpu)
        return dict(id="other " + name, name=name, cpu=cpu, mem=sum(procs[p]["mem"] for p in pids),
                    history=history, jobs=jobs(pids, procs))


# Asks Terminal or iTerm2 for the tab with this terminal; macOS lets the user agree to that once.
TABS = {
    "Terminal": """on run a
tell application "Terminal"
repeat with w in windows
repeat with t in tabs of w
if tty of t is item 1 of a then
set selected of t to true
set index of w to 1
activate
return "found"
end if
end repeat
end repeat
end tell
end run""",
    "iTerm": """on run a
tell application "iTerm2"
repeat with w in windows
repeat with t in tabs of w
repeat with s in sessions of t
if tty of s is item 1 of a then
select w
tell t to select
tell s to select
activate
return "found"
end if
end repeat
end repeat
end repeat
end tell
end run"""}


def variable(pid, name):
    """An environment variable of a process of this user, or nothing."""
    if MAC:
        found = re.findall(r"\s%s=(\S+)" % name, run("/bin/ps", "-Ewwo", "command=", "-p", str(pid)))
        return found[-1] if found else ""
    try:
        with open("/proc/%d/environ" % pid, "rb") as f:
            m = re.search(rb"(?:^|\0)%s=([^\0]+)" % name.encode(), f.read())
        return m[1].decode("utf-8", "replace") if m else ""
    except OSError:
        return ""


def go_to_rex(block):
    """Show a pane of the Rex terminal: (is it in sight now, where it is or why not), or None without Rex. What the
    Rex server focuses is not what its app shows; only the app can change that, if its user turned on Remote Control."""
    folder = "/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS"
    rex = next(filter(None, (shutil.which("rex", path=p) for p in (os.environ.get("PATH"), os.environ.get("REX_BIN_DIR"), HOME + folder) if p)), None)
    if not rex or not re.fullmatch(r"block:%s" % UUID.pattern, block):
        return None
    ask = lambda *args: subprocess.run([rex, "--timeout", "5s"] + list(args), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                       stderr=subprocess.DEVNULL, timeout=8)
    look = lambda *args: json.loads(ask(*args, "--json").stdout or b"{}")
    if ask("focus", block, "-s", block).returncode:  # the pane within its tab
        return None
    session = look("session", "inspect", block)
    place = ["session_id=%s" % session.get("session_id"), "window_id=%s" % (look("block", "inspect", block).get("block") or {}).get("window_id")]
    apps = [c for c in look("client", "ls").get("clients", ()) if (c.get("info") or {}).get("kind") == "app"]
    mine = os.environ.get("REX_BLOCK") and look("session", "inspect", os.environ["REX_BLOCK"]).get("session_id")
    # The app whodo is looked at in; there may be one on a phone too.
    apps = [c for c in apps if mine in (c.get("session_ids") or ())] or apps
    if any([ask("-C", c["client_id"], "do", "session.select", *place).returncode == 0 for c in apps]):
        return True, tx("Rex, session %s") % session.get("label", "?")
    return False, tx("Rex. To let p switch its tabs, turn on Remote Control in Rex: Settings, General")


def go_to(pid):
    """Bring the terminal of a process to the front: (did it work, where the process is, in words)."""
    try:
        rows = {}
        for line in run("ps", "-Ao", "pid=,ppid=,tty=,comm=").splitlines():
            p, parent, tty, command = line.split(None, 3)
            rows[int(p)] = (int(parent), tty, command)
        tty = rows[pid][1]
        place, inside = tx("terminal %s") % tty if "?" not in tty else tx("another program"), [pid]
        there = False
        if shutil.which("tmux"):
            for line in run("tmux", "list-panes", "-a", "-F", "#{pane_tty} #{pane_id} #{session_id} #{session_name}:#{window_index}").splitlines():
                device, pane, session, name = line.split(" ", 3)
                if device == "/dev/" + tty:
                    if os.environ.get("TMUX"):
                        run("tmux", "switch-client", "-t", pane)
                    run("tmux", "select-window", "-t", pane)
                    run("tmux", "select-pane", "-t", pane)
                    inside = [int(c) for c in run("tmux", "list-clients", "-t", session, "-F", "#{client_pid}").split()]
                    there, place = bool(inside or os.environ.get("TMUX")), "tmux " + name
                    break
        for p in inside:
            block = variable(p, "REX_BLOCK")
            found = go_to_rex(block) if block else None
            if found:
                if found[0] and MAC:
                    run("open", "-a", "Rex")
                return found
        for p in inside if MAC else ():
            device = rows[p][1] if p in rows else ""
            while p in rows:
                app = re.match(r"((?!.*/Library/).*?/([^/]+)\.app)/", rows[p][2])  # not a helper without windows
                if app:
                    tabs = TABS.get(re.sub(r"\d+$", "", app[2]))
                    if tabs and run("osascript", "-e", tabs, "/dev/" + device).strip() == "found":
                        return True, "%s, %s" % (app[2], place)
                    there = subprocess.run(["open", app[1]], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                           stderr=subprocess.DEVNULL, timeout=10).returncode == 0
                    return there, "%s, %s" % (app[2], place)
                p = rows[p][0]
        return there, place
    except (OSError, KeyError, ValueError, AttributeError, subprocess.TimeoutExpired):  # it has just ended
        return False, tx("a terminal that is closed")


# ---------------------------------------------------------------- other machines

def act(command):
    """Run a paseo command that changes something; True if it worked."""
    try:
        return subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              timeout=30).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


# Runs on the other machine: takes this program from its standard input and calls serve(). Nothing is written there.
START = ('import os,sys,time;sys.version_info<(3,9) and sys.exit(9);a=sys.argv;os.environ.update(WHODO_LANG=a[1],TZ=a[2]);'
         'time.tzset();f=os.fdopen(os.dup(0),"rb");os.dup2(os.open(os.devnull,0),0);g={"__name__":"whodo"};'
         'exec(compile(f.read(int(a[3])),"whodo","exec"),g);g["serve"](f)')
SILENCE = 90  # seconds without a word from the other side after which serve() ends


def serve(orders):
    """The far end of Machine: writes a line of JSON for every look at this computer, and carries out orders.

    It ends when the connection does. Rows carry only what changed since the last look."""
    RULES.update(json.loads(orders.readline()))
    if not (shutil.which("paseo") and shutil.which("omp")):  # SSH starts without the user's own PATH; ask an interactive shell for it
        try:
            said = subprocess.run([os.environ.get("SHELL") or "/bin/sh", "-lic", 'printf "\\n%s=%s\\n" WHODO_PATH "$PATH"'], stdin=subprocess.DEVNULL,
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=15, start_new_session=True).stdout
            os.environ["PATH"] = re.findall(r"(?m)^WHODO_PATH=(.+)$", said.decode("utf-8", "replace"))[-1]
        except (OSError, IndexError, subprocess.TimeoutExpired):
            pass
    lock, wake, heard = threading.Lock(), threading.Event(), [time.monotonic()]

    def send(**message):
        with lock:
            try:
                sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
                sys.stdout.flush()
            except OSError:
                os._exit(0)

    def carry_out(order):
        send(done=order["id"], well=act(order["command"]))
        collector.listed_at = None
        wake.set()

    def listen():
        for line in orders:
            heard[0] = time.monotonic()
            if line.strip():
                threading.Thread(target=carry_out, args=(json.loads(line),), daemon=True).start()
        os._exit(0)

    threading.Thread(target=listen, daemon=True).start()
    collector, sent, limits = Collector(), {}, None
    while time.monotonic() - heard[0] < SILENCE:
        wake.clear()
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        try:
            s = collector.snapshot()
            rows = {a["id"]: {k: v for k, v in a.items() if k != "history"} for a in s["agents"]}
            changed = [{k: v for k, v in a.items() if k == "id" or k not in sent.get(i, {}) or sent[i][k] != v} for i, a in rows.items()]
            others = [{k: v for k, v in o.items() if k != "history"} for o in s["others"]]
            if s["limits"] == limits:
                del s["limits"]
            else:
                limits = s["limits"]
            send(look=dict(s, agents=changed, others=others, history=[]))
            sent = rows
            if collector.costed < 2:
                collector.costed += 1
                continue
        except Closed:
            send(problem="closed")
        except FileNotFoundError:
            send(problem="missing")
        except Exception:  # reported over there; the next round tries again
            send(problem="broken")
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        used = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime
        wake.wait(min(15, max(EVERY, 20 * used / CORES)))  # looking may take a twentieth of a small server, not more
    os._exit(0)


def refusal(said, ssh):
    """What ssh's own words mean for the user, and what to do about it."""
    for sign, text in (("IDENTIFICATION HAS CHANGED", tx("its identity changed! Check why before you go on: ssh %s")),
                       ("verification failed", tx("not confirmed yet. Connect once: ssh %s")),
                       ("Permission denied", tx("wants a password. Give it your key, once: ssh-copy-id %s"))):
        if sign in said:
            return text % ssh
    return tx("not reachable, trying again")


NUMBER = (int, float)
ROW = dict(id=str, name=str, cpu=NUMBER, mem=NUMBER, jobs=list)
AGENT = dict(ROW, full=str, server=str, project=str, group=str, doing=str, question=str, note=str, task=str, asked=str, model=str, quiet=NUMBER,
             context=NUMBER, subs_total=NUMBER, requests=list, steps=list, tools=list, services=list, subagents=list, shared=list,
             failing=bool, stuck=bool, found=bool, new=bool, alone=bool, priced=bool)
NULLABLE = ("thinking", "ended", "plan", "usd", "today", "subs_usd")  # there, but maybe empty


def sound(s):
    """A snapshot from another machine, if it has everything the screen counts on; else ValueError. A machine with a
    changed program or another idea of this format must not take the others down with it."""
    texts = lambda values: all(isinstance(v, str) for v in values)
    maybe = lambda v: v is None or isinstance(v, NUMBER)
    if not (set(s) >= {"mem_free", "today", "limits", "off", "omp", "time"} and all(set(a) >= {"pid", *NULLABLE} for a in s["agents"])):
        raise ValueError("not a snapshot")
    right = (all(isinstance(s.get(key), NUMBER) for key in ("cpu", "disk_free", "disk_total")) and maybe(s.get("mem_free")) and maybe(s.get("today"))
             and all(isinstance(usd, NUMBER) for usd in s["hourly"]) and len(s["hourly"]) in (0, 24)
             and all(isinstance(path, str) and texts(names) for path, names in s.get("shared") or ()))
    for kind, rows in ((ROW, s["others"]), (AGENT, s["agents"])):
        for a in rows:
            right = right and all(isinstance(a.get(key), sort) for key, sort in kind.items()) and all(
                isinstance(name, str) and all(isinstance(n, NUMBER) for n in rest) and len(rest) == 3 for name, *rest in a["jobs"])
            if kind is AGENT and right:
                right = (a["group"] in COLORS and all(map(maybe, (a.get("usd"), a.get("today"), a.get("subs_usd")))) and texts(a["tools"] + a["services"] + a["subagents"])
                         and all(isinstance(r["complete"], bool) and texts((r["id"], r["tool"], r["text"])) for r in a["requests"])
                         and all((at is None or STAMP.match(at)) and texts((tool, text)) for at, tool, text in a["steps"])
                         and (a.get("ended") is None or STAMP.match(a["ended"])) and all(isinstance(path, str) and texts(names) for path, names in a["shared"])
                         and (not a.get("plan") or len(a["plan"]) == 3 and maybe(a["plan"][0]) and maybe(a["plan"][1]) and isinstance(a["plan"][2], str)))
    for p in s.get("limits") or ():
        right = right and isinstance(p["name"], str) and all(texts((a["name"], a["plan"])) and used_together(p) is not None for a in p["accounts"])
    if not right:
        raise ValueError("not a snapshot")
    return s


class Machine:
    """Another computer, watched over one SSH connection that comes back by itself."""

    def __init__(self, name, ssh):
        self.name, self.ssh = name, ssh
        self.data, self.at, self.problem = None, 0, tx("connecting…")
        self.rows, self.history = {}, collections.defaultdict(lambda: collections.deque(maxlen=240))
        self.limits = []
        self.pipe, self.lock, self.orders, self.count = None, threading.Lock(), {}, 0
        self.process, self.began = None, 0  # ssh, and when it was started
        self.retry = threading.Event()

    def command(self, size):
        self.offset = datetime.datetime.now().astimezone().utcoffset()
        offset = -int(self.offset.total_seconds()) // 60
        zone = "<LOC>%s%d:%02d" % ("-" if offset < 0 else "+", abs(offset) // 60, abs(offset) % 60)  # "today" is this user's day
        far = " ".join(["python3 -c"] + [shlex.quote(a) for a in (START, LANG, zone, str(size))])
        return ["ssh", "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=10", "-o", "ServerAliveCountMax=3",
                "-o", "Compression=yes", "--", self.ssh, far]

    def start(self):
        threading.Thread(target=self.run, daemon=True).start()
        return self

    def run(self):
        pause = EVERY
        while True:
            began = time.monotonic()
            self.retry.clear()
            try:
                self.connect()
            except OSError:  # no ssh on this computer
                self.problem = tx("not reachable, trying again")
            if time.monotonic() - began > 60:
                pause = EVERY
            self.retry.wait(pause)
            pause = min(60, 2 * pause)

    def connect(self):
        """Hold one connection until it ends."""
        with open(os.path.abspath(__file__), "rb") as f:
            program = f.read()
        odd = False
        with tempfile.TemporaryFile() as errors:
            ssh = subprocess.Popen(self.command(len(program)), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors, start_new_session=True)
            self.process, self.began = ssh, time.monotonic()
            try:
                self.rows = {}
                ssh.stdin.write(program + json.dumps(dict(RULES, machine=[])).encode() + b"\n")
                ssh.stdin.flush()
                with self.lock:
                    self.pipe = ssh.stdin
                for line in iter(lambda: ssh.stdout.readline(LINE_LIMIT), b""):
                    self.hear(line)
                    if self.offset != datetime.datetime.now().astimezone().utcoffset():
                        break  # summer time began or ended; its "today" has to follow
            except (ValueError, KeyError, TypeError, AttributeError):
                odd, self.data = True, None
            except OSError:  # it ended while the program was being sent; why is read below
                pass
            finally:
                with self.lock:
                    self.pipe = None
                    lost, self.orders = self.orders, {}
                for order in lost.values():
                    order["over"].set()
                try:
                    ssh.stdin.close()
                except OSError:
                    pass
                ssh.stdout.close()
                ssh.terminate()
                code = ssh.wait()
                errors.seek(0)
                self.problem = (tx("sends something whodo cannot read") if odd else tx("needs Python 3.9 or later") if code in (9, 127) else
                                refusal(errors.read(100_000).decode("utf-8", "replace"), self.ssh))

    def hear(self, line):
        """One line from serve(); anything else, like a greeting of the shell, is skipped."""
        try:
            message = json.loads(line)
            kinds = message.keys() & {"look", "done", "problem"}
        except (ValueError, AttributeError):
            return
        if "done" in kinds:
            with self.lock:
                order = self.orders.pop(message["done"], None)
            if order:
                order["well"] = message["well"]
                order["over"].set()
        elif "problem" in kinds:
            self.data, self.problem = None, {"closed": tx("Paseo is not running"), "missing": tx("neither Paseo nor omp was found")}.get(
                message["problem"], tx("Paseo is not responding."))
        elif "look" in kinds:
            s = message["look"]
            self.rows = {a["id"]: {**self.rows.get(a["id"], {}), **a} for a in s["agents"]}
            self.limits = s.get("limits", self.limits)
            self.data = sound(dict(s, agents=list(self.rows.values()), limits=self.limits))
            self.at, self.problem = time.monotonic(), ""
        if "done" not in kinds:
            with self.lock:
                try:
                    self.pipe.write(b"\n")  # tells serve() that someone still listens
                    self.pipe.flush()
                except (OSError, AttributeError):
                    pass

    def look(self):
        """(latest snapshot or None, what is wrong or ""). Called once per refresh, which is what the graphs count in."""
        s, problem = self.data, self.problem
        if self.process and time.monotonic() - max(self.at, self.began) > 90:
            self.process.terminate()  # it hangs; run() connects again
        if s and not problem and time.monotonic() - self.at > 45:  # connected, but it stopped looking
            problem = tx("no news from it, trying again")
        if not s or problem and time.monotonic() - self.at > 90:
            return None, problem
        rows = {key: [dict(row) for row in s[key]] for key in ("agents", "others")}
        for row in rows["agents"] + rows["others"] + [dict(id="total", cpu=s["cpu"])]:
            self.history[row["id"]].append(row["cpu"])
            row["history"] = list(self.history[row["id"]])
        for gone in self.history.keys() - {row["id"] for row in rows["agents"] + rows["others"]} - {"total"}:
            del self.history[gone]
        return dict(s, history=list(self.history["total"]), **rows), problem

    def act(self, command):
        """Like act(), on that machine."""
        order = dict(over=threading.Event(), well=False)
        with self.lock:
            if not self.pipe:
                return False
            self.count += 1
            number, self.orders[self.count] = self.count, order
            try:
                self.pipe.write(json.dumps(dict(id=number, command=command)).encode() + b"\n")
                self.pipe.flush()
            except OSError:
                self.orders.pop(number)
                return False
        order["over"].wait(40)
        return order["well"]


def add_machine(ssh, name=""):
    """Check a computer step by step and write it to the configuration; says what to do when something is missing."""
    name = " ".join(name.split())
    if not name:  # me@web.example.com:22 -> web, but a whole IP address
        host = re.sub(r"^(ssh://)?([^@]*@)?|:\d+$", "", ssh)
        name = host if re.match(r"[\d.]+$", host) else host.split(".")[0]
    section = "[machine.%s]\nssh = %s\n" % (name, ssh)
    known = next((m["name"] for m in RULES["machine"] if m["ssh"] == ssh), None)
    if known:
        print(tx("This machine is already there, as '%s'") % known)
        return 0
    try:
        read_config(section)
    except ConfigError as e:
        print("whodo: %s" % e, file=sys.stderr)
        return 2

    def failed(why):
        print(tx("Not added. %s: %s") % (name, why.replace(tx("not reachable, trying again"), tx("not reachable"))), file=sys.stderr)
        return 1

    print(tx("Connecting to %s…") % ssh, flush=True)
    try:  # with the terminal, so that ssh can ask whether to trust a computer it does not know
        tried = subprocess.run(["ssh", "-T", "-o", "ConnectTimeout=10", "-o", "PreferredAuthentications=publickey", "--", ssh, "exit 0"],
                               stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    except OSError as e:
        return failed(e.strerror)
    if tried.returncode:
        said = tried.stderr.decode("utf-8", "replace")
        # Later the same words more often mean that this computer is offline, so only this check blames the address.
        return failed(tx("no computer has this address: %s") % ssh if "Could not resolve" in said else refusal(said, ssh))
    print("✓ " + tx("SSH works without a password"), flush=True)
    machine = Machine(name, ssh).start()
    end = time.monotonic() + 45
    while machine.data is None and machine.problem == tx("connecting…") and time.monotonic() < end:
        time.sleep(.1)
    if machine.data:
        print("✓ " + tx("Connected. Open agents: %d") % len(machine.data["agents"]))
    elif machine.problem == tx("Paseo is not running"):
        print("○ " + tx("Paseo is not running there; its agents appear once it is"))
    else:
        return failed(machine.problem)
    try:
        os.makedirs(os.path.dirname(CONFIG), exist_ok=True)
        with open(CONFIG, "a+", encoding="utf-8") as f:
            f.seek(0)
            before = f.read()
            f.write(("" if not before or before.endswith("\n") else "\n") + ("\n" if before else "") + section)
    except OSError as e:
        print(tx("Could not write %s: %s") % (CONFIG, e.strerror), file=sys.stderr)
        return 1
    print("✓ " + tx("Added as '%s' to %s") % (name, CONFIG))
    print(tx("Open whodo to see it. If it is open already, restart it."))
    return 0


def merged(looks):
    """One snapshot of all machines, from (name, snapshot or None, problem) of each."""
    machines, agents, others = [], [], []
    for name, s, problem in looks:
        machines.append(dict(name=name, problem=problem, look=s))
        if s:
            agents += [dict(a, machine=name, id="%s/%s" % (name, a["id"]), lost=bool(problem)) for a in s["agents"]]
            others += [dict(o, machine=name, id="%s/%s" % (name, o["id"])) for o in s["others"]
                       if o["cpu"] >= 5 and o["name"] != tx("Kernel and small jobs")]
    seen = [m["look"] for m in machines if m["look"]]
    today = [s["today"] for s in seen if s["today"] is not None]
    return dict(time=time.strftime("%H:%M:%S"), machines=machines, agents=agents, others=sorted(others, key=lambda o: -o["cpu"]),
                limits=next((s["limits"] for s in seen if s.get("limits")), []),  # usually the same accounts everywhere
                today=sum(today) if today else None, hourly=[sum(hour) for hour in zip(*(s["hourly"] for s in seen if s["hourly"]))])


def at_machine(a):
    """' · server' behind a name when there are several machines."""
    return " · " + a["machine"] if a.get("machine") else ""


# ---------------------------------------------------------------- plain words

def seconds_since(ts):
    if not ts:
        return 0
    return max(0, int(time.time() - moment(ts).timestamp()))


def moment(ts):
    try:
        return datetime.datetime.strptime(ts[:19], "%Y-%m-%dT%H:%M:%S").replace(tzinfo=datetime.timezone.utc)
    except ValueError:  # the 31st of a short month
        return datetime.datetime.fromtimestamp(0, datetime.timezone.utc)


def lasted(s):
    return tx("%d s") % s if s < 60 else tx("%d min") % (s // 60) if s < 3600 else tx("%d h") % (s // 3600) if s < 172800 else tx("%d d") % (s // 86400)


def ago(s):
    return tx("just now") if s < 60 else lasted(s) + tx(" ago")


def gigabytes(m):
    return localized("%.1f GB" % m)


def money(usd):
    if usd is None:
        return "…"
    return "$" + localized("%.2f" % usd if usd < 100 else "{:,.0f}".format(usd))


def title(name, project):
    """'Shop · Fix the cart' in project 'shop' -> ('Shop', 'Fix the cart')."""
    project = re.sub(r"^project-|-app$", "", project)
    head, dot, rest = name.partition(" · ")
    if dot and fold(head) == fold(project):
        return head, rest
    # Paseo cuts an unnamed session's first message at 60 characters and uses it as the name.
    return project[:1].upper() + project[1:], tx("Untitled session") if len(name) >= 58 else name


def fold(text):
    """Lower case without Turkish letters, so 'isaret' finds 'İşaret'."""
    return text.translate(str.maketrans("İIıŞşĞğÜüÖöÇç", "iiissgguuoocc")).lower()


def helper(args):
    """True for processes that only carry others: shells, waits, omp's own workers, interpreters with nothing to run."""
    return bool(re.match(r"omp\b|(\S*/)?((ba|z)?sh|sleep|tail|tee|lockf|flock|caffeinate|uv|npm|pnpm)(\s|$)|-\w*sh\b|\[.*\] <defunct>|"
                         r"\S*esbuild|npm exec|\S*[Pp]ython[\d.]*(\s*$|.*/runner-\w+\.py)|\S*python\S* -c from multiprocessing", args))


def jobs(pids, procs):
    """The heaviest real work among these processes: (what, CPU share, GB, seconds alive)."""
    real = sorted((p for p in pids if not helper(procs[p]["args"])), key=lambda p: (-procs[p]["cpu"], -procs[p]["mem"]))
    return [(job_name(procs[p]["args"]), procs[p]["cpu"] / CORES, procs[p]["mem"], procs[p]["age"])
            for p in real[:6]]


def job_name(args):
    """A command line without folders and options: 'python report.py weekly'."""
    app = re.match(r"/Applications/([^/]+)\.app/", args)
    if app:
        return app.group(1)
    args = discreet(args[:2000])  # before the options go: they tell what is a password
    kept = [w.rstrip("/").rpartition("/")[2] for w in args.split() if not w.startswith("-") and w != "•••"]
    return " ".join(kept)[:200] or args[:200]


def tool_name(args):
    if helper(args):
        return None
    for pat, name in ((r"qemu-system", tx("Android emulator")), (r"typescript/bin/tsc|/tsc ", tx("Type check")),
                      (r"--test\b|--test-|\bvitest|\bjest", tx("Tests")), (r"expo start", tx("App server")),
                      (r"^(\S*/)?git ", "Git"), (r"^(\S*/)?gh ", "GitHub"), (r"xcodebuild(?!mcp)", tx("iOS build")),
                      (r"^(\S*/)?(cargo|rustc)\b", tx("Rust build")), (r"^\S*python", "Python"), (r"^(\S*/)?node\b", "Node")):
        if re.search(pat, args, re.I):
            return name
    return None


def queued(own, procs, kids):
    """(name, seconds) of a configured wait while nothing but shells runs under it; else None."""
    turns = [p for p in own if rule_for("wait", procs[p]["args"])]
    below = [c for p in turns for c in tree(p, kids) if c in procs]
    if turns and all(re.match(r"(\S*/)?(bash|sh|sleep|lockf|flock|grep|ps)\b|omp __omp", procs[c]["args"]) for c in below):
        oldest = max(turns, key=lambda p: procs[p]["age"])
        return rule_for("wait", procs[oldest]["args"])["name"], procs[oldest]["age"]
    return None


READERS = set("sed grep rg cat head tail ls wc jq awk find fd stat diff less nl tree du cut sort uniq file cd echo date "
              "printf test true git pwd which type tr column xargs".split())
SCRIPTS = re.compile(r"(python[\d.]*|node|uvx?|deno|bun|ruby|bash|sh|perl)$|.*\.(sh|py|mjs|js)$")
# What a shell command is for; the first match wins.
PURPOSES = tuple((re.compile(pattern), text) for pattern, text in (
    (r"\badb\b|\bsimctl\b", tx("Trying it on a phone")),
    (r"\b(vitest|jest|pytest|unittest)\b|--test\b|\b(pnpm|npm|yarn|bun|cargo)( run)? (test|check)\b", tx("Running tests")),
    (r"\bxcodebuild\b|\bgradlew\b|\btsc\b|\b(pnpm|npm|yarn|bun|cargo)( run)? build\b", tx("Building")),
    (r"\b(eslint|prettier|biome|ruff|mypy|clippy)\b", tx("Checking code")),
    (r"\bgit (\S+ )?(commit|push|rebase|merge|cherry-pick|tag|add)\b", tx("Saving its changes")),
    (r"\bpaseo (send|run)\b", tx("Talking to other agents")),
    (r"\bcat >|\btee \S|\bsed -i|\bperl -\S*i|^(mkdir|cp|mv|rm) ", tx("Preparing files")),
    (r"\b(curl|wget|yt-dlp)\b", tx("Fetching from the web")),
    (r"(^|[;&|] *)gh ", tx("Working on GitHub")),
))


def purpose(command):
    """What a shell command does, in plain words."""
    command = tidy(command).split("<<")[0].strip()
    for pattern, text in PURPOSES:
        if pattern.search(command):
            return text
    words = [re.sub(r"^\s*(export\s+)?(\w+=\S*(\s+|$))+", "", part).split() for part in re.split(r"[;|&]+", command)]
    first = [os.path.basename(w[0]) for w in words if w]
    if any(SCRIPTS.match(f) for f in first):
        return tx("Running a script")
    return tx("Reading code and logs") if first and first[0] in READERS else tx("Running a command")


def action(tool, detail):
    if tool in ("edit", "write", "ast_edit"):
        return tx("Editing files")
    if tool in ("read", "grep", "glob", "lsp"):
        return tx("Reading code")
    if tool == "eval":
        return tx("Running code")
    if tool == "web_search":
        return tx("Searching the web")
    if tool == "wait":
        return tx("Waiting")
    if tool == "ask":
        return tx("Asking you a question")
    if tool == "todo":
        return tx("Updating its to-do list")
    if tool == "task" or "agent" in tool:
        return tx("Talking to other agents")
    if "terminal" in tool:
        return tx("Using a terminal")
    if "heartbeat" in tool or "schedule" in tool:
        return tx("Setting a reminder")
    if tool == "bash":
        return purpose(detail)
    return tx("Using a tool: ") + tool.rpartition("__")[2] if tool else tx("Working")


def doing(status, attention, session, tools, cpu, quiet, queue, subs, busy):
    """(group, plain sentence, looks stuck) for one agent; `busy`: a process it started is still at work."""
    if attention == "permission":
        return "needs", tx("Needs your permission"), False
    if attention == "error" or status == "error":
        return "needs", tx("Failed and stopped"), False
    loaded = cpu * CORES >= 20
    if status == "idle":
        if loaded:
            return "idle", tx("Done, a job is still running"), False
        return "idle", (tx("Done, not viewed (%s)") if attention == "finished" else tx("Done, your turn (%s)") if attention == "reply" else
                        tx("Idle (%s)")) % ago(quiet), False
    if status not in ("running", "initializing"):
        return "waiting", tx("Status: ") + status, False
    if session and session.approvals:
        return "needs", tx("Needs your permission"), False
    running = list(session.running.values()) if session else []
    if any(tool == "ask" for _, tool, _ in running):
        return "needs", tx("Asking you a question"), False
    if queue is not None:
        return "waiting", "%s (%s)" % (queue[0], lasted(queue[1])), False
    for tool, text in ((tx("Tests"), tx("Running tests")), (tx("Type check"), tx("Checking code for errors")),
                       (tx("iOS build"), tx("Building the iOS app"))):
        if tool in tools:
            return "working", text, False
    active = [step for step in running if step[1] != "wait"]
    if active:
        since, tool, detail = active[0]
        age = seconds_since(since)
        return "working", action(tool, detail) + (" (%s)" % lasted(age) if age >= 120 else ""), False
    if running or (session and session.turn_over):
        if subs:
            return "working", tx("Waiting for its subagents"), False
        if loaded:
            return "working", tx("Its background job is running"), False
        if busy:
            return "waiting", tx("Waiting for its background job"), False
        if running:
            return "waiting", tx("Waiting for an update (%s)") % lasted(quiet), quiet > 1800
        return "waiting", tx("Turn ended, no jobs running (%s)") % lasted(quiet), quiet > 300
    if quiet > 600:
        return "waiting", tx("No answer from the model (%s)") % lasted(quiet), True
    # Without a readable log the state is all Paseo tells; say so instead of guessing.
    return "working", tx("Thinking") if session and session.when else tx("Working, details unavailable"), False


def other_name(v, procs):
    app = re.search(r"/Applications/([^/]+)\.app/", v["args"])
    if app:
        return app.group(1) + tx(" (app)")
    cur = v
    while cur:
        rule = rule_for("load", cur["args"])
        if rule:
            return rule["name"]
        cur = procs.get(cur["ppid"])
    if "/CoreSimulator/" in v["args"]:
        return tx("iPhone simulator")
    if "qemu-system" in v["args"]:
        return tx("Android emulator")
    base = os.path.basename(v["args"].split()[0]).strip("():")  # '(name)' has just ended; 'nginx: worker'
    if base.startswith(("mds", "mdworker")):
        return tx("macOS file indexing (Spotlight)")
    if MAC and v["args"].startswith(("/System/", "/usr/")):
        return "macOS"
    if re.match(r"\[.*\]$", v["args"]):  # no command line; the name may hold a slash: [kworker/0:1]
        return tx("Linux kernel")
    return {"omp": tx("omp (other sessions)"), "node": tx("Node processes nobody here started")}.get(base, base)


def notices(s):
    """(is urgent, who or what, text), most urgent first."""
    out = [(True, a["name"] + at_machine(a), a["doing"] + (": " + a["question"] if a["question"] else ""))
           for a in s["agents"] if a["group"] == "needs"]
    out += [(True, a["name"] + at_machine(a), tx("Failing repeatedly")) for a in s["agents"] if a["failing"]]
    out += alarms(s)
    top = max(s["agents"] + s["others"], key=lambda a: a["cpu"], default=None)
    if top and top["cpu"] >= 20:
        out.append((False, top["name"] + at_machine(top), tx("Highest load, %.0f%%") % top["cpu"]))
    out += [(False, a["name"] + at_machine(a), tx("Silent for %s, may be stuck") % lasted(a["quiet"])) for a in s["agents"] if a["stuck"]]
    return out


def news(s):
    """{what it is: text} of what deserves a notification. The text says who and why, but not the command an agent asks
    for: a locked screen may show it. The key stays the same while the matter does, so it is told once."""
    out = {(a["id"], a["doing"]): "%s: %s" % (a["name"] + at_machine(a), a["doing"]) for a in s["agents"] if a["group"] == "needs"}
    out.update({(a["id"], "failing"): "%s: %s" % (a["name"] + at_machine(a), tx("Failing repeatedly")) for a in s["agents"] if a["failing"]})
    out.update({what: "%s: %s" % (what, text) for urgent, what, text in alarms(s) if urgent})
    return out


def alarms(s):
    """The notices that are about no single agent, so no row of the list tells them."""
    out = []
    for look, where in [(m["look"], " · " + m["name"]) for m in s["machines"] if m["look"]] if "machines" in s else [(s, "")]:
        if look["mem_free"] is not None and look["mem_free"] < 15:
            out.append((True, tx("Memory is low") + where, tx("The computer may slow down")))
        if look["disk_free"] < min(30, look["disk_total"] / 10):
            out.append((True, tx("Disk space is low") + where, tx("%.0f GB left") % look["disk_free"]))
    for p in s.get("limits", ()):
        for key, tier, used, renews in used_together(p):
            if used >= 90:
                left = lasted(max(60, int(renews - time.time()))) if renews else "?"
                out.append((True, tx("%s limit almost used up") % (p["name"] + (" " + tier.title() if tier else "") + " " + span(key)),
                            tx("%s used, next reset in %s") % (tx("%.0f%%") % used, left)))
    for look, where in [(m["look"], " · " + m["name"]) for m in s["machines"] if m["look"]] if "machines" in s else [(s, "")]:
        shared = look.get("shared") or ()
        for path, names in shared[:1]:  # each agent's details have all of its own
            out.append((False, tx("Same file") + where, tx("%s, changed by %s") % (os.path.basename(path), tx(" and ").join(names))
                        + (tx(", and %d more files") % (len(shared) - 1) if len(shared) > 1 else "")))
        if look.get("off"):
            out.append((False, tx("Paseo is not running") + where, tx("Only what runs without it is listed")))
    return out


# ---------------------------------------------------------------- screen

GROUPS = (("needs", tx("NEEDS YOU")), ("working", tx("WORKING")), ("waiting", tx("WAITING")), ("idle", tx("IDLE")))
# Load is averaged over half a minute, so rows do not trade places at every refresh.
SORTS = ((tx("name"), lambda a: (a["project"], a["name"])),
         (tx("load"), lambda a: -round(sum(a["history"][-10:]) / len(a["history"][-10:]))),
         (tx("cost"), lambda a: -(a["usd"] or 0)))
OK, WAIT, BAD, DIM, HEAD, LINE = 1, 2, 3, 4, 5, 6
LIT = 10  # added to a color's number: the same color on the selected row's background
# Status colors on a dark background are the terminal theme's own. The grays, and every color on a light background,
# are fixed shades that keep text at WCAG's 4.5:1. LINE only draws rules and gauge tracks, never text.
ANSI = {OK: curses.COLOR_GREEN, WAIT: curses.COLOR_YELLOW, BAD: curses.COLOR_RED, HEAD: curses.COLOR_CYAN}
# light background? -> colors, colors on the selected row, its text, its background
SHADES = {
    False: ({**ANSI, DIM: 246, LINE: 239}, {**ANSI, DIM: 250, LINE: 243}, 255, 237),
    True: ({OK: 22, WAIT: 94, BAD: 124, HEAD: 24, DIM: 241, LINE: 250}, {OK: 22, WAIT: 94, BAD: 124, HEAD: 24, DIM: 239, LINE: 247}, 232, 254),
}
COLORS = {"needs": BAD, "working": OK, "waiting": WAIT, "idle": DIM}
MARKS = {"needs": "▲", "working": "●", "waiting": "◐", "idle": "○"}
HELP = (
    (tx("LOOK AROUND"), ""), ("↑ ↓", tx("Select a row (PgUp / PgDn to go faster)")), ("Enter", tx("Open or close the selected row's details")),
    ("Esc", tx("Go back, clear the search")), ("/", tx("Search by name, project, machine, activity or tool")),
    ("s", tx("Sort by name, load or cost")), (tx("i"), tx("Show all idle agents, or only the latest results you have not viewed")),
    ("o", tx("Overview: who finished while you were away or in the last hour, who may be stuck, today's cost and your limits")), ("", ""),
    (tx("ACT ON AN AGENT"), ""), ("a", tx("Allow or deny what the selected agent asks for. Shows the whole request first.")),
    ("m", tx("Write to the selected agent. Does not interrupt its work; asks before sending.")),
    ("x", tx("Stop the selected agent; asks first. It is not deleted, a message resumes it.")),
    ("p", tx("Go to the selected agent, to read all of it or to answer its question: opens it in the Paseo app, or brings its terminal to the front")), ("", ""),
    (tx("THE PROGRAM"), ""), ("n", tx("Send a notification when an agent needs you (on, off)")), ("l", tx("Switch to Turkish / Türkçe")), ("r", tx("Refresh now")),
    ("q", tx("One step back; closes the program on the main screen. Agents keep working.")),
    ("Ctrl+C", tx("Close the program from anywhere")), ("", ""),
    (tx("GROUPS"), ""), (tx("Needs you"), tx("Asks for permission, has a question, or failed and stopped. Look here first.")),
    (tx("Working"), tx("Doing something right now")), (tx("Waiting"), tx("Has a task but waits for its turn, for news or for another job")),
    (tx("Idle"), tx("Finished. 'Not viewed': its result was not opened in Paseo yet. 'Your turn': it waits in its terminal for your next message.")),
    (tx("Other load"), tx("What else keeps the computer busy. Press Enter to see what is inside.")),
    (tx("Machines"), tx("Other computers whose agents join this screen. Add one with: whodo --add-machine me@server")), ("", ""),
    (tx("COLUMNS"), ""), (tx("Load"), tx("Share of its computer's whole processor. The small graph is the last half minute.")),
    (tx("Memory"), tx("RAM in use")),
    (tx("Cost"), tx("Since the session began, subagents included. An estimate at API prices; a subscription is billed differently.")),
    (tx("Today"), tx("Estimated cost of every omp session on a computer since midnight, archived and closed ones included")),
    (tx("Limits"), tx("How much of your subscriptions is used, all accounts of a provider together: of 5 hours and of 7 days. Each account is in the overview (o).")),
)
ABOUT = {
    tx("macOS file indexing (Spotlight)"): tx("macOS makes new files searchable. Grows when agents write many files, and ends by itself."),
    "macOS": tx("The system's own work."),
    tx("Kernel and small jobs"): tx("Everything too small to list alone, and the system kernel's own work."),
    tx("omp (other sessions)"): tx("omp sessions opened in a terminal, outside Paseo."),
}


def tidy(command):
    """A command without the folder change in front and with the home folder as ~."""
    return re.sub(r"^cd \S+\s*(&&|;)\s*", "", command).replace(HOME, "~")


def split_time(text):
    """'Test sırası bekliyor (52 dk)' -> ('Test sırası bekliyor', '52 dk')."""
    main, _, rest = text.partition(" (")
    return main, rest.rstrip(")")


def bar(cpu, color, width=10):
    """[(offset, text, color, attr)]: a gauge in half-cell steps."""
    halves = min(2 * width, max(1, round(cpu / 100 * 2 * width))) if cpu >= 0.5 else 0
    full = "━" * (halves // 2) + "╸" * (halves % 2)
    return [(0, full, color, curses.A_BOLD), (len(full), "─" * (width - len(full)), LINE, 0)]


def trail(values, peak, width):
    """One line of small bars, latest at the right; quiet moments stay empty."""
    return "".join(" " if v < 1 else "▁▂▃▄▅▆▇█"[min(7, int(v / peak * 8))] for v in values[-width:]).rjust(width)


def graph(values, peak, width, height):
    """A filled curve in braille dots, two values per cell, latest at the right: (cells still without data, lines)."""
    values = values[-2 * width:]
    values = values[len(values) % 2:]
    empty = width - len(values) // 2
    levels = [max(1, min(4 * height, round(v / peak * 4 * height))) for v in values]
    dots = (0x40, 0x04, 0x02, 0x01), (0x80, 0x20, 0x10, 0x08)  # of a cell's left and right half, bottom up
    lines = []
    for row in reversed(range(height)):
        line = ""
        for i in range(0, len(levels), 2):
            line += chr(0x2800 + sum(dot for side in (0, 1) for n, dot in enumerate(dots[side]) if levels[i + side] > 4 * row + n))
        lines.append(line)
    return empty, lines


def columns(values, height):
    """Upright bars, two cells wide with a gap, as lines from the top."""
    peak = max(values) or 1
    levels = [round(v / peak * 8 * height) for v in values]
    return [" ".join(2 * " ▁▂▃▄▅▆▇█"[max(0, min(8, level - 8 * row))] for level in levels) for row in reversed(range(height))]


# Parts of an emoji on which terminals and curses disagree how wide they are: one such sign would shift the rest of its row.
UNSTEADY = re.compile("([\u00a9-\u3299]\ufe0f|[\U0001f000-\U0001f3fa\U0001f400-\U0001faff]\ufe0f?) ?|[\u20e3\ufe00-\ufe0f\U0001f3fb-\U0001f3ff]")


def steady(text):
    """Text without signs that would. Pictures that are two cells wide everywhere stay."""
    if text.isascii():
        return text
    return UNSTEADY.sub(lambda m: m[0].replace("\ufe0f", "") if m[1] and unicodedata.east_asian_width(m[1][0]) in "WF" else "", text)


def cells(text):
    return len(text) if text.isascii() else sum(0 if unicodedata.category(c) in ("Mn", "Me", "Cf") else
                                                2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in steady(text))


def clip(text, room):
    if cells(text) <= room:
        return text
    used = 0
    for i, c in enumerate(text):
        used += cells(c)
        if used > room - 1:
            return text[:i] + "…"


def visible(text):
    """Text with nothing hidden in it: characters that print nothing, reorder a line or would be left out by steady()
    are spelled out."""
    return "".join(c if c == "\n" or c.isprintable() and steady(c) == c else "\\x%02x" % ord(c) if ord(c) < 256 else "\\u%04x" % ord(c)
                   for c in text.replace("\r\n", "\n").expandtabs(4))


def shorten(name, room):
    """A name cut in the middle: its end, often a number, tells similar ones apart."""
    if cells(name) <= room or room < 12:
        return clip(name, room)
    end = "," + name.rpartition(",")[2]
    if "," not in name or len(end) > room // 3:
        end = name[-(room // 3):]
    return clip(name, room - cells(end)) + end


def light_background():
    """Whether the terminal's background is light; None when it does not say."""
    try:
        tty = os.open("/dev/tty", os.O_RDWR | os.O_NOCTTY)
    except OSError:
        return None
    reply = b""
    try:
        before = termios.tcgetattr(tty)
        quiet = termios.tcgetattr(tty)
        quiet[3] &= ~(termios.ICANON | termios.ECHO)
        try:
            termios.tcsetattr(tty, termios.TCSANOW, quiet)
            # Every terminal answers the second question, so its answer ends the wait even if the first is ignored.
            os.write(tty, b"\x1b]11;?\x1b\\\x1b[c")
            end = time.monotonic() + 0.5
            while not re.search(rb"\x1b\[\?[\d;]*c", reply) and select.select([tty], [], [], max(0, end - time.monotonic()))[0]:
                reply += os.read(tty, 256)
        finally:
            termios.tcsetattr(tty, termios.TCSAFLUSH, before)
    except (OSError, termios.error):
        return None
    finally:
        os.close(tty)
    rgb = re.search(rb"rgb:([0-9a-fA-F]+)/([0-9a-fA-F]+)/([0-9a-fA-F]+)", reply)
    if not rgb:
        return None
    red, green, blue = (int(part, 16) / (16 ** len(part) - 1) for part in rgb.groups())
    return 0.299 * red + 0.587 * green + 0.114 * blue > 0.5


def about(name):
    """A sentence explaining a row of OTHER LOAD, or nothing."""
    return ABOUT.get(name) or next((r["about"] for r in RULES["load"] if r["name"] == name), "")


def load_state():
    try:
        with open(STATE) as f:
            kept = json.load(f)
        return dict(sort=int(kept["sort"]) % len(SORTS), idle=bool(kept["idle"]), alerts=bool(kept["alerts"]),
                    last=float(kept.get("last") or 0), lang=str(kept.get("lang") or ""))
    except (OSError, ValueError, KeyError, TypeError):
        return dict(sort=0, idle=False, alerts=False, last=0.0, lang="")


def save_state(changes):
    """Write down what changed. The rest is read again: another window may have changed it."""
    kept = load_state()
    kept.update(changes, last=max(kept["last"], changes.get("last", 0)))
    part = "%s.%d" % (STATE, os.getpid())
    try:
        os.makedirs(os.path.dirname(STATE), exist_ok=True)
        with open(part, "w") as f:
            json.dump(kept, f)
        os.replace(part, STATE)  # at once, so a crash or a second window never leaves half a file
    except OSError:  # the choice still holds until the screen closes
        pass


AWAY = 600  # seconds without a key after which the user counts as away


class Screen:
    def __init__(self, win, collector, light, machines=()):
        self.win, self.collector = win, collector
        self.machines = {m.name: m for m in machines}  # the others; empty when only this computer is watched
        self.data, self.error, self.version, self.at = None, False, 0, time.monotonic()
        self.view = None  # the data being drawn; the refresh thread only replaces self.data
        self.selected, self.moved, self.top = None, False, 0  # until a key moves it, the first row stays selected
        self.detail, self.help, self.scroll, self.more = None, False, 0, False
        self.query, self.typing, self.kept = "", False, load_state()
        self.said, self.said_until, self.said_well = "", 0, True  # what the last key did, shown for a moment
        self.ask = None  # the message, stop or permission being prepared: kind, agent, text or request, sure, at
        self.answered = set()  # permission requests answered here, see whose()
        self.draft = None  # (agent, text) of a message that was given up or failed, see whose()
        self.problem, self.closed = "", False  # why there is no fresh data; is it only that Paseo is not running?
        self.tab = None  # the terminal title last set
        self.restart = False  # start again in another language
        self.summary = None  # start of the period the open summary covers
        self.away = None  # start of an absence not looked at yet
        self.welcome = not self.kept["last"]  # the very first time, until a key is pressed
        if self.kept["last"] and time.time() - self.kept["last"] > AWAY:
            self.away = self.kept["last"]
        self.kept["last"] = time.time()
        self.lit = False  # put() draws on the selected row
        self.left, self.edge = 0, None  # columns put() draws between; None is the window's own edge
        self.groups, self.fresh = {}, {}  # agent id -> its group so far; -> until when it counts as just finished
        self.place = 0  # the selected row's number, for when it disappears
        self.zones, self.touch = [], None  # (line, from, to, key or row id) that react to a tap; are taps asked for?
        curses.mouseinterval(0)
        self.wake = threading.Event()
        curses.curs_set(0)
        self.color = curses.has_colors() and not os.environ.get("NO_COLOR")
        self.shades = self.color and curses.COLORS >= 256
        self.gray = self.shades and light is not None  # the background is known, so grays can be exact
        if self.color:
            curses.use_default_colors()
            colors, lit, text, back = SHADES[bool(light)]
            for pair in colors:
                known = self.gray or pair in ANSI
                curses.init_pair(pair, (colors[pair] if self.gray else ANSI[pair]) if known else -1, -1)
                if self.shades:
                    curses.init_pair(LIT + pair, lit[pair], back)
            if self.shades:
                curses.init_pair(LIT, text, back)
        win.timeout(250)
        threading.Thread(target=self.refresh, daemon=True).start()

    @staticmethod
    def whose(agent, request=""):
        """What tells an agent and its requests from all others: copies of a machine share the ids."""
        return agent.get("machine", ""), agent["full"], request

    def refresh(self):
        urgent = None
        while True:
            self.wake.clear()
            try:
                self.data, self.error, self.at = self.look(), False, time.monotonic()
                now = news(self.data)
                fresh, urgent = [now[key] for key in now if key not in urgent] if urgent is not None else [], now
                self.version += 1
                if self.collector.costed < 2:
                    self.collector.costed += 1
                    continue
                if self.kept["alerts"]:
                    for text in sorted(fresh):
                        notify(text)
            except Exception as e:  # shown on screen; the next round tries again
                self.problem = (tx("Neither Paseo nor omp was found. Install one of them, then press r to try again.") if isinstance(e, FileNotFoundError)
                                else tx("Paseo is not responding. Retrying automatically."))
                self.error, self.closed = True, isinstance(e, Closed)
                self.version += 1
            self.wake.wait(EVERY)

    def look(self):
        """This computer's snapshot, or one of all machines."""
        if not self.machines:
            return self.collector.snapshot()
        looks = []
        try:
            looks.append((tx("here"), self.collector.snapshot(), ""))
        except FileNotFoundError:  # no Paseo here: only the others count
            pass
        except Closed:
            looks.append((tx("here"), None, tx("Paseo is not running")))
        except Exception:  # shown on this computer's line; the others go on
            looks.append((tx("here"), None, tx("Paseo is not responding.")))
        return merged(looks + [(m.name,) + m.look() for m in self.machines.values()])

    def stale(self):
        return self.error or time.monotonic() - self.at > 20

    # ---- drawing

    def put(self, y, x, text, color=0, attr=0, width=None):
        h, w = self.win.getmaxyx()
        x += self.left
        room = min((self.edge or w) - x - 1, width if width is not None else w)
        if not 0 <= y < h or room <= 0:
            return
        text = clip("".join(c for c in steady(text) if c.isprintable()), room)
        if self.lit:
            attr |= curses.color_pair(LIT + color) if self.shades else curses.A_REVERSE
        elif color in (DIM, LINE) and not self.gray:
            attr |= curses.A_DIM
        elif self.color:
            attr |= curses.color_pair(color)
        try:
            self.win.addstr(y, x, text, attr)
        except curses.error:  # a double-width character crossed the right edge
            pass

    def put_right(self, y, end, text, color=0, attr=0):
        self.put(y, end - cells(text), text, color, attr)

    def size(self):
        """(lines, columns) to draw in. On a phone the last line is left to footer(), which needs two there."""
        h, w = self.win.getmaxyx()
        return h - (w < PHONE), w

    def footer(self, *keys):
        """Key hints as (key, what it does). When room is short the later ones drop out, but never the very last."""
        h, w = self.size()
        room = 2 if w < PHONE else 1
        if time.monotonic() < self.said_until:
            for i, line in enumerate(self.wrapped(2, ("✓ " if self.said_well else "! ") + self.said, room)):
                self.put(h - 1 + i, 2, line, OK if self.said_well else BAD, curses.A_BOLD)
            return

        def placed(keys):
            """[(line, column, key, text)]"""
            out, y, x = [], 0, 2
            for key, text in keys:
                width = cells(key) + 1 + cells(text)
                if x + width > w - 1 and x > 2:
                    y, x = y + 1, 2
                out.append((y, x, key, text))
                x += width + 3
            return out
        while len(keys) > 1 and placed(keys)[-1][0] >= room:
            keys = keys[:-2] + keys[-1:]
        for y, x, key, text in placed(keys):
            self.put(h - 1 + y, x, key, HEAD, curses.A_BOLD)
            self.put(h - 1 + y, x + cells(key) + 1, text, DIM)
            pressed = {"Enter": "\n", "Esc": "\x1b", "↓": curses.KEY_NPAGE, tx("Space"): " "}.get(key, key)
            if pressed != "↑↓":
                self.zones.append((h - 1 + y, x - 1, x + cells(key) + cells(text) + 2, pressed))

    def heading(self, text, color, more="", width=None):
        """Parts of a section title with a thin line to the right edge."""
        width = width or self.win.getmaxyx()[1]
        parts, x = [(2, text, color, curses.A_BOLD)], 3 + cells(text)
        if more:
            parts.append((x, more, DIM, 0))
            x += cells(more) + 1
        return parts + [(x, "─" * max(0, width - 2 - x), LINE, 0)]

    def agents(self):
        words = fold(self.query).split()
        order = [g for g, _ in GROUPS]
        # An idle agent that still loads the machine is never hidden, and none disappears while it is looked at.
        # The latest results nobody looked at are shown too: they wait for the user, if not urgently.
        now = time.monotonic()
        last = lambda a: (not a["ended"], a["quiet"])  # those that ended at an unknown time come last
        results = [a["id"] for a in sorted((a for a in self.view["agents"] if a.get("new") or a.get("alone")), key=last)[:5]]
        found = [a for a in self.view["agents"] if (a["group"] != "idle" or self.kept["idle"] or words or a["cpu"] >= 2 or a["id"] in results or
                                                    self.fresh.get(a["id"], 0) > now or self.moved and a["id"] == self.selected)
                 and all(w in fold(" ".join([a["name"], a["project"], a["doing"], a["id"]] + a["tools"])) for w in words)]  # the id has the machine
        by = SORTS[self.kept["sort"]]
        # Sorted by name, idle ones still start with the latest to finish.
        key = lambda a: last(a) if by is SORTS[0] and a["group"] == "idle" else by[1](a)
        return sorted(found, key=lambda a: (order.index(a["group"]), key(a), a["id"]))

    def rows(self):
        return self.agents() + ([] if self.query else self.view["others"])

    def load(self, cpu, history=(), peak=25):
        """[(offset, text, color, attr)] for one load: its last half minute, then the number ending at 15."""
        color = BAD if cpu >= 20 else WAIT if cpu >= 8 else OK if cpu >= 0.5 else DIM
        number = tx("%.0f%%") % cpu
        return ([(0, trail(history, peak, 10), color, 0)] if history else []) + [(15 - len(number), number, color, 0)]

    def curve(self, values, peak, x, width, height, color):
        """Lines of parts drawing a graph; the time before the first value is a plain base line."""
        empty, lines = graph(values, peak, width, height)
        parts = [[(x + empty, line, color, 0)] for line in lines]
        parts[-1].append((x, "⣀" * empty, LINE, 0))
        return parts

    def header(self, w, tall):
        """Draw the top of the screen; returns the line after it."""
        s = self.view
        stale = self.stale()
        if stale and w < PHONE:  # no room for a title beside it
            closed = self.error and self.closed
            self.put(0, 2, (tx("Paseo is off, data %s") if closed else tx("! No answer, data %s")) % s["time"], WAIT if closed else BAD)
            return self.machine_lines(w) if "machines" in s else self.phone_line(1, 2, s) + 1
        self.put(0, 2, tx("MY AGENTS"), HEAD, curses.A_BOLD)
        if stale and self.error and self.closed:
            self.put_right(0, w - 2, tx("Paseo is not running, data is from %s") % s["time"], WAIT)
        else:
            self.put_right(0, w - 2, tx("! Paseo is not responding, data is from %s") % s["time"] if stale else s["time"], BAD if stale else DIM)
        if not stale:
            x, end, phone = 5 + cells(tx("MY AGENTS")), w - 4 - len(s["time"]), w < PHONE
            count = collections.Counter(a["group"] for a in s["agents"])
            for n, mark, text, color in (
                    (count["needs"], MARKS["needs"], tx("%d needs you") if count["needs"] == 1 else tx("%d need you"), BAD),
                    (len(self.stuck()), "!", tx("%d may be stuck"), WAIT), (count["working"], MARKS["working"], tx("%d working"), OK),
                    (count["waiting"], MARKS["waiting"], tx("%d waiting"), 0), (count["idle"], MARKS["idle"], tx("%d idle"), DIM)):
                text = "%s%d" % (mark, n) if phone else text % n
                if n:
                    if x + cells(text) > end:
                        break
                    self.put(0, x, text, color, curses.A_BOLD if color in (BAD, WAIT) else 0)
                    x += cells(text) + (2 if phone else 3)
            if self.kept["alerts"] and x + cells(tx("notifications on")) <= end:
                self.put_right(0, end, tx("notifications on"), DIM)
        if "machines" in s:
            return self.machine_lines(w)
        if w < PHONE:
            return self.phone_line(1, 2, s) + 1
        word, color = (tx("very busy"), BAD) if s["cpu"] >= 85 else (tx("busy"), WAIT) if s["cpu"] >= 60 else (tx("calm"), OK)
        share = tx("agents %.0f%%") % sum(a["cpu"] for a in s["agents"])
        today = "–" if not s.get("omp", True) else tx("counting") if s["today"] is None else money(s["today"])
        if tall:
            number = tx("%.0f%%") % s["cpu"]
            self.put(2, 2, tx("CPU"), DIM)
            self.put(2, 11, number, color, curses.A_BOLD)
            self.put(2, 12 + len(number), word, color)
            self.put(3, 11, share, DIM)
            width = min(120, w - 58)
            for i, parts in enumerate(self.curve(s["history"], 100, w - 30 - width, width, 3, color)):
                for x, text, tint, attr in parts:
                    self.put(2 + i, x, text, tint, attr)
            self.put(4, 11, tx("last %s") % lasted(min(len(s["history"]), 2 * width) * EVERY), DIM)
            used = None if s["mem_free"] is None else 100 - s["mem_free"]
            for i, (label, value, tint) in enumerate((
                    (tx("Memory"), "?" if used is None else tx("%d%% used") % used,
                     0 if used is None or used <= 70 else WAIT if used <= 85 else BAD),
                    (tx("Today "), today, 0), ("Disk", tx("%.0f GB free") % s["disk_free"], 0))):
                self.put(2 + i, w - 26, label, DIM)
                self.put_right(2 + i, w - 2, value, tint, curses.A_BOLD)
            return 5
        gauges, x = w >= 104, 2
        self.put(2, x, tx("CPU"), DIM)
        x += cells(tx("CPU")) + 1
        if gauges:
            for dx, text, tint, attr in bar(s["cpu"], color):
                self.put(2, x + dx, text, tint, attr)
            x += 11
        now = tx("%.0f%% %s") % (s["cpu"], word)
        self.put(2, x, now, color, curses.A_BOLD)
        self.put(2, x + len(now) + 2, share, DIM)
        x += len(now) + len(share) + 5
        if s["mem_free"] is not None:
            used = 100 - s["mem_free"]
            color = BAD if used > 85 else WAIT if used > 70 else OK
            self.put(2, x, tx("Memory"), DIM)
            x += cells(tx("Memory")) + 1
            if gauges:
                for dx, text, tint, attr in bar(used, color):
                    self.put(2, x + dx, text, tint, attr)
                x += 11
            text = tx("%d%% used") % used
            self.put(2, x, text, color, curses.A_BOLD)
            x += len(text) + 3
        for label, value in ((tx("Today "), today), ("Disk ", tx("%.0f GB free") % s["disk_free"])):
            if x + len(label) + len(value) <= w - 2:
                self.put(2, x, label, DIM)
                self.put(2, x + len(label), value, 0, curses.A_BOLD)
                x += len(label) + len(value) + 3
        return 3

    def limits_line(self, y, w, x=0):
        """How much of the subscriptions is used, on line y if there are any; returns the line after it."""
        limits = self.view.get("limits")
        if not limits or self.win.getmaxyx()[0] < 16:  # a low window is for the agents; the overview has them
            return y
        phone = w < PHONE
        if not phone:
            self.put(y, 2, tx("Limits"), DIM)
        x = start = 2 if phone else max(x, 4 + cells(tx("Limits")))
        gap = 1 if phone else 2
        for p in limits:
            shares = [(tx("%.0f%%") % used, "/" + (tx("%dd") % (key // 86400) if key >= 86400 else tx("%dh") % (key // 3600)),
                       BAD if used >= 90 else WAIT if used >= 70 else 0) for key, tier, used, _ in used_together(p) if not tier]
            if not shares:
                continue
            if x > start and x + cells(p["name"]) + sum(gap + cells(a + b) for a, b, _ in shares) > w - 1:
                self.zones.append((y, 0, w, "o"))
                y, x = y + 1, start
            self.put(y, x, p["name"], DIM if phone else 0)
            x += cells(p["name"]) + 1
            for number, window, color in shares:
                self.put(y, x, number, color, curses.A_BOLD)
                self.put(y, x + cells(number), window, DIM)
                x += cells(number + window) + gap
            x += 1 if phone else 3
        if not phone:
            self.put(y, x - 2, tx("used"), DIM)
        self.zones.append((y, 0, w, "o"))
        return y + 1

    def group_heading(self, group, label, shown, w):
        """The title line of a group, or None if it is empty. Hidden agents are counted, unseen results too."""
        found = [a for a in self.view["agents"] if a["group"] == group]
        hidden = [] if self.query else [a for a in found if a not in shown]
        if not hidden and not any(a["group"] == group for a in shown):
            return None
        more = str(sum(a["group"] == group for a in shown) + len(hidden))
        if hidden:
            new = sum(bool(a.get("new")) for a in hidden)
            more += tx("  %d hidden") % len(hidden) + (tx(", %d not viewed") % new if new else "") + ("" if w < PHONE else tx(", i to show"))
        return self.heading("%s %s" % (MARKS[group], label), COLORS[group], more, w)

    def limit_lines(self, w):
        """The overview's table: one line per account."""
        lines = []
        first, column = (9, 13) if w < PHONE else (26, 18)
        for p in self.view.get("limits") or ():
            together = used_together(p)
            many = len(p["accounts"]) > 1
            lines.append([(2, p["name"], 0, curses.A_BOLD)] + ([(4 + cells(p["name"]), tx("%d accounts") % len(p["accounts"]), DIM, 0)] if many and w >= PHONE else []) +
                         [(first + i * column, span(key) + (" " + tier.title() if tier else ""), DIM, 0) for i, (key, tier, _, _) in enumerate(together)])
            for a in p["accounts"]:
                own = {(v["key"], v["tier"]): v for v in a["windows"]}
                parts = [(4, clip(a["name"] or "–", first - 5), 0 if many else DIM, 0)]
                if w >= PHONE and a["plan"]:
                    parts.append((5 + cells(a["name"] or "–"), clip(a["plan"], first - 6 - cells(a["name"] or "–")), DIM, 0))
                for i, (key, tier, _, _) in enumerate(together):
                    v = own.get((key, tier))
                    if v:
                        number = tx("%.0f%%") % v["used"]
                        parts.append((first + i * column + 4 - cells(number), number, BAD if v["used"] >= 90 else WAIT if v["used"] >= 70 else 0, curses.A_BOLD))
                        if v["resets"] and v["used"]:
                            parts.append((first + i * column + 6, lasted(max(60, int(v["resets"] - time.time()))), DIM, 0))
                lines.append(parts)
        more = tx("used, resets in") if w < PHONE else tx("used, and time until reset")
        return [[], self.heading(tx("LIMITS"), HEAD, more, w)] + lines if lines else []

    def phone_line(self, y, x, s):
        """The state of one computer in as many words as fit; returns the line."""
        w = self.win.getmaxyx()[1]
        used = None if s["mem_free"] is None else 100 - s["mem_free"]
        for label, value, tint in (
                (tx("CPU"), tx("%.0f%%") % s["cpu"], BAD if s["cpu"] >= 85 else WAIT if s["cpu"] >= 60 else OK),
                (tx("Memory"), "?" if used is None else tx("%.0f%%") % used, 0 if used is None or used <= 70 else WAIT if used <= 85 else BAD),
                (tx("Today "), "–" if not s.get("omp", True) else money(s["today"]), 0)):
            label = label.strip()
            if x + cells(label) + 1 + len(value) > w - 1:
                break
            self.put(y, x, label, DIM)
            self.put(y, x + cells(label) + 1, value, tint, curses.A_BOLD)
            x += cells(label) + len(value) + 3
        return y

    def machine_lines(self, w):
        """One line per machine at the top of the screen; returns the line after them."""
        machines, room = self.view["machines"], max(2, self.win.getmaxyx()[0] // 4)
        if len(machines) > room:  # those with a problem first
            machines = sorted(machines, key=lambda m: not m["problem"])[:room - 1]
        name_w = min(12 if w < PHONE else 20, max(cells(m["name"]) for m in machines))
        y = 1 if w < PHONE else 2
        for m in machines:
            s = m["look"]
            self.put(y, 2, shorten(m["name"], name_w), 0, curses.A_BOLD)
            x = 4 + name_w
            if m["problem"]:
                self.put(y, x, m["problem"], DIM if m["problem"] == tx("connecting…") else WAIT)
            elif s and w < PHONE:
                self.phone_line(y, x, s)
            elif s:
                word, color = (tx("very busy"), BAD) if s["cpu"] >= 85 else (tx("busy"), WAIT) if s["cpu"] >= 60 else (tx("calm"), OK)
                used = None if s["mem_free"] is None else 100 - s["mem_free"]
                self.put(y, x, tx("CPU"), DIM)
                x += cells(tx("CPU")) + 5
                self.put_right(y, x, tx("%.0f%%") % s["cpu"], color, curses.A_BOLD)
                self.put(y, x + 1, word, color)
                x += 13
                if w >= 112:
                    self.put(y, x, trail(s["history"][-10:], 100, 10), color)
                    x += 13
                for label, value, width, tint in (
                        (tx("Memory"), "?" if used is None else tx("%d%% used") % used, 20, 0 if used is None or used <= 70 else WAIT if used <= 85 else BAD),
                        (tx("Today "), "–" if not s.get("omp", True) else tx("counting") if s["today"] is None else money(s["today"]), 18, 0),
                        ("Disk", tx("%.0f GB free") % s["disk_free"], 19, 0)):
                    if x + width <= w - 2:
                        self.put(y, x, label, DIM)
                        self.put_right(y, x + width, value, tint, curses.A_BOLD)
                    x += width + 3
            y += 1
        if len(machines) < len(self.view["machines"]):
            self.put(y, 2, tx("and %d more machines") % (len(self.view["machines"]) - len(machines)), DIM)
            y += 1
        return y

    def card_view(self):
        """The list on a phone: two lines per agent instead of a table."""
        h, w = self.size()
        y = self.limits_line(self.header(w, False), w) + 1
        first, rows = y, []  # rows: (agent, key or None, parts)
        for urgent, what, text in alarms(self.view)[:2 if h >= 20 else 1 if h >= 14 else 0]:
            self.put(y, 2, "▲" if urgent else "!", BAD if urgent else WAIT, curses.A_BOLD)
            self.put(y, 4, what, 0, curses.A_BOLD)
            self.put(y, 6 + cells(what), text, BAD if urgent else WAIT)
            y += 1
        since = self.absent() if h >= 14 else None
        for line in self.wrapped(2, tx("Welcome. ↑ ↓ choose an agent, Enter looks inside, ? explains the rest."), 2) if self.welcome else ():
            self.put(y, 2, line, HEAD)
            y += 1
        ended = self.news(since)[0] if since else ()
        if ended:
            self.put(y, 2, "o", HEAD, curses.A_BOLD)
            self.put(y, 4, tx("%d finished since you last looked") % len(ended))
            y += 1
        y += y > first
        shown = self.agents()
        number = lambda a: [(w - 17 + x, text, tint, attr) for x, text, tint, attr in self.load(a["cpu"])]
        for group, label in GROUPS:
            title = self.group_heading(group, label, shown, w)
            if title:
                rows.append((tx("i") if group == "idle" else None, title))  # a tap on it shows or hides the idle ones
            for a in [a for a in shown if a["group"] == group]:
                place = clip(a.get("machine") or a["project"], w // 3)
                doing = a["doing"] + (": " + a["question"] if a["question"] else "")
                rows.append((a, [(4, shorten(a["name"], w - 8 - cells(place)), 0, curses.A_BOLD), (w - 2 - cells(place), place, DIM, 0)]
                             + self.sign(a)))
                rows.append((a, [(4, clip(doing, w - 11), DIM if a.get("lost") or group == "idle" else BAD if group == "needs" else WAIT if a["stuck"] else 0, 0)]
                             + number(a)))
            if title:
                rows.append((None, []))
        if not shown and self.query:
            rows += [(None, [(2, line, 0, 0)]) for line in self.wrapped(2, tx("Nothing matches “%s”. Esc clears the search.") % self.query, 3)]
        elif not self.view["agents"] and not any(m["problem"] for m in self.view.get("machines", ())):
            rows += [(None, [(2, line, 0, 0)]) for line in self.wrapped(2, tx("No open agents. Start one in Paseo or with omp, and it shows up here."), 3)]
        if self.view["others"] and not self.query:
            rows.append((None, self.heading(tx("OTHER LOAD"), DIM, "", w)))
            rows += [(o, [(4, clip(o["name"] + at_machine(o), w - 11), 0, 0)] + number(o)) for o in self.view["others"]]
        room = max(2, h - y - 2)
        mine = [i for i, (a, _) in enumerate(rows) if isinstance(a, dict) and a["id"] == self.selected] or [0]
        top = next((i for i, (a, _) in enumerate(rows) if isinstance(a, dict)), 0)  # the first row that can be selected
        self.top = 0 if mine[0] <= top else min(max(self.top, mine[-1] - room + 1), mine[0], max(0, len(rows) - room))
        for a, parts in rows[self.top:self.top + room]:
            self.lit = isinstance(a, dict) and a["id"] == self.selected
            if self.lit:
                self.put(y, 1, " " * (w - 2))
                self.put(y, 1, "▌", HEAD)
            for x, text, color, attr in parts:
                self.put(y, x, text, color, attr)
            self.lit = False
            if a:
                self.zones.append((y, 0, w, ("row", a["id"]) if isinstance(a, dict) else a))
            y += 1
        chosen = next((a for a in self.rows() if a["id"] == self.selected), None)
        free = room - len(rows)
        if chosen and free >= 6 and not self.ask:  # only rows that would stay empty
            peek = self.peek(chosen, w)[:min(free - 1, 12)]
            for i, parts in enumerate(peek):
                for x, text, color, attr in parts:
                    self.put(h - 2 - len(peek) + i, x, text, color, attr)
        below = len(rows) - room - self.top
        if len(rows) > room:
            self.put_right(h - 2, w - 2, tx("↓ %d more") % below if below > 0 else tx("↑ more above"), DIM)
        if self.typing:
            self.put(h - 1, 2, tx("Search: %s▏") % self.query, HEAD, curses.A_BOLD)
            self.put(h, 2, tx("%d / %d agents   Enter done   Esc cancel") % (len(shown), len(self.view["agents"])), DIM)
        else:
            self.footer(*([("Esc", tx("clear search (%s)") % clip(self.query, 10))] if self.query else []), *([("Enter", tx("details"))] if chosen else []),
                        *self.agent_keys(chosen), ("o", tx("overview")), ("/", tx("search")), ("q", tx("quit")), ("?", tx("all keys")))

    def sign(self, a):
        """The mark left of a name, for the few that deserve a look."""
        if a["failing"] or a["stuck"]:
            return [(2, "!", BAD if a["failing"] else WAIT, curses.A_BOLD)]
        return [(2, "✓", OK, curses.A_BOLD)] if self.fresh.get(a["id"], 0) > time.monotonic() else []

    def pane(self, a, top, left, w):
        """The details of the selected row beside the list, as far as they fit."""
        h = self.win.getmaxyx()[0]
        room = h - 2 - top
        for y in range(top, h - 2):
            self.put(y, left, "│", LINE)
        self.left = left + 1
        lines = self.detail_lines(a, w - left - 1, True)
        for y, parts in enumerate(lines[:room]):
            for x, text, color, attr in parts:
                self.put(top + y, x, text, color, attr)
        if len(lines) > room:
            self.put_right(h - 2, w - left - 3, tx("Enter for more"), DIM)
        self.left = 0

    def list_view(self):
        h, w = self.win.getmaxyx()
        w = full = min(w, 240)
        tall = w >= 104 and h >= 30
        names = [m["name"] for m in self.view.get("machines", ())]
        beside = 4 + min(20, max(map(cells, names))) if names else 11 if tall else 0  # in line with what is above
        y = self.header(w, tall)
        if tall and self.view.get("limits"):  # a subject of its own, not one more line about the computer
            y += 1
        first = y = self.limits_line(y, w, beside) + 1
        split = w >= SPLIT and h >= 20
        if split:  # the list keeps the room it needs, the rest shows the selected row
            w = self.edge = min(120, max(84, w * 11 // 20))
        notes = alarms(self.view)
        limit = 3 if h >= 24 else 1 if h >= 14 else 0
        for i, (urgent, what, text) in enumerate(notes[:limit]):
            self.put(y, 2, "▲" if urgent else "!", BAD if urgent else WAIT, curses.A_BOLD)
            self.put(y, 4, what, 0, curses.A_BOLD, w - 48)
            x = 6 + min(cells(what), w - 48)
            self.put(y, x, text, BAD if urgent else WAIT)
            if i == limit - 1 and len(notes) > limit:
                self.put(y, x + cells(text) + 2, tx("and %d more") % (len(notes) - limit), DIM)
            y += 1
        if self.welcome:
            self.put(y, 2, tx("Welcome. ↑ ↓ choose an agent, Enter looks inside, ? explains the rest."), HEAD)
            y += 1
        since = self.absent()
        ended = self.news(since)[0] if since and h >= 14 else ()
        if ended:  # who is stuck stands in the first line, for as long as it lasts
            text = tx("%d finished since you last looked") % len(ended)
            self.put(y, 2, "o", HEAD, curses.A_BOLD)
            self.put(y, 4, text)
            self.put(y, 6 + cells(text), ago(int(time.time() - since)), DIM)
            y += 1
        y += y > first
        # name | project | doing | how long | load | memory | cost; narrow windows drop cost, project and the small graph
        shown, lines = self.agents(), []
        peak = max([25] + [v for a in shown + self.view["others"] for v in a["history"][-10:]])  # one scale for all rows
        # With several machines, which one matters more than the project, and in a narrow window more than the memory.
        # What the list is sorted by is always there.
        wide, all_of_it, by_cost = w >= 100, w >= 112, self.kept["sort"] == 2
        cost = all_of_it or by_cost
        memory = (not names or w >= 90) and (all_of_it or not by_cost)
        memory_end = w - (12 if cost else 2)
        load_x = memory_end - (9 if memory else 0) - 15
        until = load_x if wide else load_x + 10
        project_w = max([len(a["project"]) for a in shown] + [len(tx("Project"))]) + 2 if (all_of_it if names else wide) else 0
        longest = max([cells(a["name"]) for a in shown] + [20])
        machine_w = min(18, max(map(cells, names + [tx("Machine")])) + 2) if names and w >= 76 else 0
        name_w = max(8, min(longest, until - 4 - project_w - machine_w - (36 if wide else 32 if machine_w else 35)))
        project_x = 6 + name_w
        machine_x = project_x + project_w
        doing_x = machine_x + machine_w
        sort = self.kept["sort"]
        self.put(y, 4, "Agent" + (" ▴" if sort == 0 else ""), DIM)
        if project_w:
            self.put(y, project_x, tx("Project"), DIM)
        if machine_w:
            self.put(y, machine_x, tx("Machine"), DIM)
        self.put(y, doing_x, tx("Doing"), DIM)
        self.put_right(y, load_x + 15, tx("▾ Load") if sort == 1 else tx("Load"), DIM)
        if memory:
            self.put_right(y, memory_end, tx("Memory"), DIM)
        if cost:
            self.put_right(y, w - 2, tx("▾ Cost") if sort == 2 else tx("Cost"), DIM)
        y += 1
        for group, label in GROUPS:
            title = self.group_heading(group, label, shown, w)
            if title:
                lines += [title] + [a for a in shown if a["group"] == group] + [[]]
        if not shown and self.query:
            lines.append([(2, tx("Nothing matches “%s”. Esc clears the search.") % self.query, 0, 0)])
        elif not self.view["agents"] and not any(m["problem"] for m in self.view.get("machines", ())):
            lines += [[(2, tx("No open agents. Start one in Paseo or with omp, and it shows up here."), 0, 0)], []]
        if self.view["others"] and not self.query:
            lines += [self.heading(tx("OTHER LOAD"), DIM, "", w)] + self.view["others"]
        room = max(1, h - y - 2)
        places = [i for i, a in enumerate(lines) if isinstance(a, dict)]
        at = next((i for i in places if lines[i]["id"] == self.selected), 0)
        self.top = 0 if places and at == places[0] else min(max(self.top, at - room + 1), at, max(0, len(lines) - room))
        for a in lines[self.top:self.top + room]:
            if isinstance(a, list):
                for x, text, color, attr in a:
                    self.put(y, x, text, color, attr)
                y += 1
                continue
            self.lit = a["id"] == self.selected
            mark = curses.A_BOLD if self.lit else 0
            if self.lit:
                self.put(y, 1, " " * (w - 2))
                self.put(y, 1, "▌", HEAD)
            if machine_w:
                self.put(y, machine_x, a["machine"], DIM, 0, machine_w - 2)
            if "group" in a:
                for x, text, tint, attr in self.sign(a):
                    self.put(y, x, text, tint, attr)
                name = shorten(a["name"], name_w)
                self.put(y, 4, name, 0, mark)
                for word in fold(self.query).split():
                    found = fold(name).find(word)
                    if found >= 0:
                        self.put(y, 4 + cells(name[:found]), name[found:found + len(word)], HEAD, curses.A_BOLD | curses.A_UNDERLINE)
                if project_w:
                    self.put(y, project_x, a["project"], DIM, 0, project_w - 2)
                text, since = split_time(a["doing"])
                if a["question"]:
                    text += ": " + a["question"]
                room_left = until - doing_x - 1
                # Without a connection it is only what the agent did last.
                self.put(y, doing_x, text, DIM if a.get("lost") else BAD if a["group"] == "needs" else WAIT if a["stuck"] else 0, mark, room_left)
                if a.get("plan") and a["group"] != "idle" and a["plan"][0] < a["plan"][1]:  # how far it is on its own list
                    since = "  ".join(filter(None, [since, "%d/%d" % tuple(a["plan"][:2])]))
                if since and cells(text) + 2 + cells(since) <= room_left:
                    self.put(y, doing_x + cells(text) + 2, since, DIM)
                if cost:
                    self.put_right(y, w - 2, money(a["usd"]) if a.get("priced", True) else "–", DIM)
            else:
                self.put(y, 4, a["name"], 0, mark, machine_x - 6 if machine_w else until - 5)
            for x, text, tint, attr in self.load(a["cpu"], a["history"][-10:] if wide else (), peak):
                self.put(y, load_x + x, text, tint, attr)
            if memory:
                self.put_right(y, memory_end, gigabytes(a["mem"]), DIM)
            self.lit = False
            y += 1
        if len(lines) > room:
            below = len(lines) - room - self.top
            self.put_right(h - 2, w - 2, tx("↓ %d more") % below if below > 0 else tx("↑ more above"), DIM)
        chosen = next((a for a in lines if isinstance(a, dict) and a["id"] == self.selected), None)
        free = room - len(lines)
        self.edge = None
        if split:
            if chosen:
                self.pane(chosen, first, w, full)
        elif chosen and free >= 6:  # only rows that would stay empty
            peek = self.peek(chosen, w)[:min(free - 1, 8)]
            for i, parts in enumerate(peek):
                for x, text, color, attr in parts:
                    self.put(h - 2 - len(peek) + i, x, text, color, attr)
        if self.typing:
            self.put(h - 1, 2, tx("Search: %s▏") % self.query, HEAD, curses.A_BOLD)
            self.put(h - 1, 4 + cells(tx("Search: %s▏") % self.query), tx("%d / %d agents   Enter done   Esc cancel") % (len(shown), len(self.view["agents"])), DIM)
        else:
            self.footer(*([("Esc", tx("clear search (%s)") % self.query)] if self.query else []), *([("Enter", tx("details"))] if chosen else []),
                        *self.agent_keys(chosen), ("o", tx("overview")), ("/", tx("search")), ("q", tx("quit")),
                        *self.visit_key(chosen), ("?", tx("all keys")))

    def visit_key(self, a):
        """The hint for p, unless agent_keys() has it already."""
        return [("p", tx("go to its terminal") if a.get("alone") else tx("open in Paseo"))] if a and "group" in a and not self.asks_more(a) else []

    def agent_keys(self, a):
        """Hints for what can be done with this row right now."""
        if not a or "group" not in a:
            return []
        if a.get("alone"):  # nobody but its own terminal can talk to it
            return [("p", tx("answer in its terminal"))] if self.asks_more(a) else []
        return ([("a", tx("allow or deny"))] if self.requests(a) else [("p", tx("answer in Paseo"))] if self.asks_more(a) else []) + [
            ("m", tx("message"))] + ([("x", tx("stop"))] if a["group"] != "idle" else [])

    def asks_more(self, a):
        """Whether it asks what cannot be answered here: a question wants more than yes or no."""
        return a["group"] == "needs" and bool(a.get("alone")) or bool(a["question"]) and not a["requests"]

    def requests(self, a):
        """The permission requests of an agent that were not answered here yet."""
        return [r for r in a["requests"] if self.whose(a, r["id"]) not in self.answered]

    def peek(self, a, w):
        """A few lines on the selected row, for the space under a short list."""
        lines = [self.heading(a["name"], HEAD, a.get("machine", ""), w)]
        if "group" not in a:
            return lines + [[(2, text, 0, 0)] for text in self.wrapped(2, about(a["name"]), 2)] + self.job_lines(a, w)[:4]
        said = a["question"] or a["note"] or a["task"]
        label = tx("Asks for") if a["question"] else tx("Reply") if a["note"] else tx("Task")
        for i, text in enumerate(self.wrapped(12, said, 3)):
            lines.append([(2, label if i == 0 else "", DIM, 0), (12, text, 0, 0)])
        return lines + ([[]] if said else []) + self.step_lines(a, w)[:4]

    def job_lines(self, a, w):
        lines = []
        for name, cpu, mem, age in a["jobs"]:
            long, size = lasted(age), gigabytes(mem)
            lines.append(([(2, clip(name, w - 34), 0, 0), (w - 18 - len(long), long, DIM, 0)] if w >= 46 else [(2, clip(name, w - 24), 0, 0)]) +
                         [(w - 26 + x, t, c, m) for x, t, c, m in self.load(cpu)] + [(w - 2 - len(size), size, DIM, 0)])
        return lines

    def step_lines(self, a, w):
        """The latest steps first; the same step in a row once."""
        lines, last, before = [], None, None
        for ts, tool, text in reversed(a["steps"]):
            what = action(tool, text), tidy(text)
            if what == before:
                continue
            at = moment(ts).astimezone().strftime("%H:%M") if ts else ""
            if w < PHONE:
                lines.append([(2, at if at != last else "", DIM, 0), (9, what[0], 0, 0)])
                lines += [[(9, what[1], DIM, 0)]] if what[1] else []
            else:
                lines.append([(2, at if at != last else "", DIM, 0), (12, clip(what[0], 28), 0, 0), (41, clip(what[1], max(8, w - 43)), DIM, 0)])
            last, before = at, what
        return lines

    def page(self, lines, *keys):
        """Draw lines of (x, text, color, attr) parts, scrolled to fit."""
        h, w = self.size()
        room = h - 2
        self.scroll = max(0, min(self.scroll, len(lines) - room))
        for y, parts in enumerate(lines[self.scroll:self.scroll + room]):
            for x, text, color, attr in parts:
                self.put(y, x, text, color, attr)
        if len(lines) > room:
            left = len(lines) - room - self.scroll
            if w < PHONE:  # its keyboard has no PgDn
                self.put_right(h - 2, w - 2, tx("↓ %d more") % left if left > 0 else tx("↑ more above"), DIM)
                keys = keys[:1] + (((tx("Space"), tx("more")),) if left > 0 else (("g", tx("to the top")),)) + keys[1:]
            else:
                self.put_right(h - 2, w - 2, tx("↓ PgDn, %d more") % left if left > 0 else tx("↑ PgUp for more"), DIM)
        self.footer(*keys, *([] if self.help else [("?", tx("all keys"))]))

    def wrapped(self, x, value, limit, width=150):
        """Lines of text that fit right of x; double-width text wraps at fewer letters."""
        room = max(10, (min(width, self.win.getmaxyx()[1]) - x - 2) * len(value) // max(1, cells(value)))
        return textwrap.wrap(value, room, max_lines=limit, placeholder=" …", break_on_hyphens=False)

    def whole(self, text, width=150):
        """All of a request, line by line as it was written."""
        room = max(10, min(self.win.getmaxyx()[1], width) - 4)
        return [part for line in visible(text).split("\n")
                for part in textwrap.wrap(line, room if cells(line) == len(line) else room // 2, drop_whitespace=False) or [""]]

    def request_page(self, ask):
        """The lines of a permission request that fit on the screen. A complete one can be allowed once its end was shown."""
        lines, room = self.whole(ask["request"]["text"]), max(1, self.size()[0] - 10)
        ask["top"] = max(0, min(ask["top"], len(lines) - room))
        ask["read"] = ask["read"] or ask["request"]["complete"] and ask["top"] + room >= len(lines)
        return lines[ask["top"]:ask["top"] + room]

    def detail_view(self, a):
        self.page(self.detail_lines(a, min(self.win.getmaxyx()[1], 150)), ("Esc", tx("back")), ("↑↓", tx("previous / next")),
                  *self.agent_keys(a), *self.visit_key(a))

    def detail_lines(self, a, w, pane=False):
        """All about one row, w columns wide: what it says before what it uses. In the pane, beside the list, a bit shorter."""
        agent = "group" in a
        head = lambda text, more="": [[], self.heading(text, HEAD, more, w)]
        ids = [] if pane else [row["id"] for row in self.rows()]
        place = "%d / %d" % (ids.index(a["id"]) + 1, len(ids)) if a["id"] in ids else ""
        start = tx("MY AGENTS") + " › "
        x = 2 + cells(start)
        name = shorten(a["name"], w - 6 - x - len(place) - (2 + cells(a["project"] + at_machine(a)) if agent else 0))
        lines = [[(2, start, HEAD, 0), (x, name, 0, curses.A_BOLD), (w - 2 - len(place), place, DIM, 0)]]
        phone = w < PHONE
        if phone or pane:  # the name gets the whole line
            lines = [[(2, shorten(a["name"], w - 6 - len(place)), 0, curses.A_BOLD), (w - 2 - len(place), place, DIM, 0)]]
        if agent:
            text, since = split_time(a["doing"])
            if phone or pane:
                lines.append([(2, a["project"] + at_machine(a), DIM, 0)])
            else:
                lines[0].insert(2, (x + 2 + cells(name), a["project"] + at_machine(a), DIM, 0))
            since = since or tx("last active ") + ago(a["quiet"])
            lines.append([(2, MARKS[a["group"]] + " " + text, COLORS[a["group"]], curses.A_BOLD),
                          (6 + cells(text), since if 6 + cells(text + since) < w else ago(a["quiet"]), DIM, 0)])
        else:
            lines += [[(2, text, DIM, 0)] for text in self.wrapped(2, about(a["name"]), 3, w)]
        steps = head(tx("LATEST STEPS"), tx("newest first")) + self.step_lines(a, w) if agent and a["steps"] else []
        if agent:
            for request in self.requests(a):
                lines += head(tx("ASKS FOR"), request["tool"]) + [[(2, text, 0, 0)] for text in self.whole(request["text"], w)]
            if self.asks_more(a) and a["question"]:
                lines += head(tx("ASKS FOR")) + [[(2, text, 0, 0)] for text in self.wrapped(2, a["question"], 9, w)]
            for label, value, limit in ((tx("LATEST REPLY"), a["note"], 6), (tx("LATEST PROMPT"), a["asked"] if a["asked"] != a["task"] else "", 3),
                                        (tx("TASK"), a["task"], 4)):
                if value:
                    lines += head(label) + [[(2, text, 0, 0)] for text in self.wrapped(2, value, limit, w)]
        if pane:
            lines += steps[:10]
        lines += head(tx("RESOURCES"))
        color = BAD if a["cpu"] >= 20 else WAIT if a["cpu"] >= 8 else OK
        number = tx("%.0f%%") % a["cpu"]
        width = min(w - 19, 60)
        seen = a["history"][-2 * width:]
        lines.append([(2, tx("Load"), DIM, 0), (17, number, color, curses.A_BOLD)] + ([] if phone else [
                      (23, tx("highest %.0f%% in the last %s") % (max(seen), lasted(len(seen) * EVERY)), DIM, 0)]))
        if max(seen) >= 1:  # a graph of nothing says less than the 0% above
            lines += self.curve(seen, max(20, max(seen)), 17, width, 3 if self.win.getmaxyx()[0] >= 30 and not pane else 2, color) + [[]]
        facts = [(tx("Memory"), gigabytes(a["mem"]))]
        if agent:
            subs = a["subagents"]
            facts = [
                (tx("Warning"), tx("Most of its latest attempts failed") if a["failing"] else ""),
                (tx("Memory"), gigabytes(a["mem"]) + ("" if a["found"] else tx("   process not found, load and memory incomplete"))),
                (tx("Same file"), "; ".join(tx("%s, also changed by %s") % (path, tx(" and ").join(names)) for path, names in a.get("shared") or ())),
                (tx("To-do list"), (tx("%d of %d done") % tuple(a["plan"][:2]) + (tx(", now: %s") % a["plan"][2] if a["plan"][2] else "")) if a.get("plan") else ""),
                (tx("Cost"), tx("not known") if not a.get("priced", True) else money(a["usd"]) if a["today"] is None else
                 tx("%s   today %s%s") % (money(a["usd"]), money(a["today"]),
                                          tx("   subagents' share %s") % money(a["subs_usd"]) if a["subs_usd"] else "")),
                ("Model", tx("%s, thinking level %s") % (a["model"], a["thinking"])),
                (tx("Context"), tx("%dk tokens") % (a["context"] // 1000) if a["context"] else ""),
                (tx("Subagents"), (tx("%d working: %s   %d in total") % (len(subs), ", ".join(subs), a["subs_total"]) if subs
                               else tx("none working, %d in total") % a["subs_total"]) if a["subs_total"] else ""),
                (tx("Tools"), ", ".join(a["tools"])),
                (tx("Open services"), ", ".join(a["services"])),
                (tx("omp session") if a.get("alone") else tx("Paseo ID"), a["full"] if a.get("alone") else a["id"].rpartition("/")[2])]
        for label, value in facts:
            for i, text in enumerate(self.wrapped(17, value, 3, w)):
                lines.append([(2, label if i == 0 else "", BAD if label == tx("Warning") else WAIT if label == tx("Same file") else DIM, 0), (17, text, 0, 0)])
        if a["jobs"]:
            lines += head(tx("RUNNING JOBS") if agent else tx("INSIDE"), tx("time, load, memory")) + self.job_lines(a, w)
        return lines if pane else lines + steps

    def absent(self):
        """Start of the absence whose news were not opened yet, or None."""
        return self.kept["last"] if time.time() - self.kept["last"] > AWAY else self.away

    def news(self, since):
        """(agents that finished since then, latest first; agents that look stuck)."""
        ended = [a for a in self.view["agents"] if a["group"] == "idle" and a["ended"] and moment(a["ended"]).timestamp() >= since]
        return (sorted(ended, key=lambda a: a["ended"], reverse=True),
                self.stuck())

    def stuck(self):
        return [a for a in self.view["agents"] if (a["stuck"] or a["failing"]) and a["group"] != "needs"]

    def summary_view(self):
        w = min(self.win.getmaxyx()[1], 150)
        ended, stuck = self.news(self.summary)
        hour = lambda t: datetime.datetime.fromtimestamp(t).strftime("%H:%M")
        lines = [[(2, tx("OVERVIEW"), HEAD, curses.A_BOLD), (4 + cells(tx("OVERVIEW")), tx("since %s, last %s") % (hour(self.summary), lasted(int(time.time() - self.summary))), DIM, 0)]]
        needs = [a for a in self.view["agents"] if a["group"] == "needs"]
        hourly = self.view["hourly"]
        numbers = []  # what does not need the user comes after those who do
        if w >= 80 and any(hourly):
            now, top = datetime.datetime.now().hour, hourly.index(max(hourly))
            numbers += [[], self.heading(tx("COST TODAY"), HEAD, "%s  %s" % (money(self.view["today"]), tx("by hour")), w)]
            for line in columns(hourly, 3):
                numbers.append([(2, line[:3 * now], HEAD, 0), (2 + 3 * now, line[3 * now:], HEAD, curses.A_BOLD)])
            numbers[-1] += [(2 + 3 * i, "▁▁", LINE, 0) for i, usd in enumerate(hourly) if line[3 * i] == " "]
            numbers.append([(2 + 3 * i, "%02d" % i, DIM, 0) for i in range(0, 24, 3)] +
                         ([(77, tx("highest %s at %02d:00") % (money(hourly[top]), top), DIM, 0)] if w >= 106 else []))
        numbers += self.limit_lines(w)
        for label, color, rows in ((tx("▲ NEEDS YOU"), BAD, needs), (tx("! MAY BE STUCK"), WAIT, stuck), (tx("○ FINISHED"), OK, ended)):
            if rows is ended:
                lines += numbers
            if not rows:
                continue
            lines += [[], self.heading(label, color, str(len(rows)), w)]
            for a in rows:
                at = moment(a["ended"]).astimezone().strftime("%H:%M") if a["ended"] else ""
                what = a["question"] or a["doing"] if a["group"] == "needs" else tx("Failing repeatedly") if a["failing"] else (
                    a["doing"] if a["stuck"] else a["note"] or tx("No final message"))
                lines.append([(2, at, DIM, 0), (9, a["name"], 0, curses.A_BOLD), (11 + cells(a["name"]), a["project"] + at_machine(a), DIM, 0)])
                lines += [[(9, text, DIM, 0)] for text in self.wrapped(9, what, 2)]
        if not (needs or stuck or ended):
            lines += [[], [(2, tx("No agent finished or got stuck in this time."), 0, 0)]]
        self.page(lines, ("Esc", tx("back")))

    def ask_view(self):
        """The message, stop or permission being prepared, over the bottom of the screen."""
        h, w = self.size()
        ask, a = self.ask, self.ask["agent"]
        stop, permit = ask["kind"] == "stop", ask["kind"] == "permit"
        prompt = self.wrapped(2, tx("Stop this agent?") if stop else tx("Send this message?") if not permit else
                              tx("Allow this?") if ask["request"]["complete"] else
                              tx("Only a part of it is known here, so it cannot be allowed. Decide in Paseo, or deny it."), 3)
        if stop:
            text, hint = self.wrapped(2, tx("Its current work is interrupted. The agent is kept, and a message resumes it."), 3), ""
        elif permit:
            text, hint = self.request_page(ask), ask["request"]["tool"] + ask["place"]
        else:
            text = self.wrapped(2, ask["text"] + ("" if ask["sure"] else "▏"), 100)[-max(1, h - 10):] or ["▏"]
            hint = tx("Idle, your message starts it again") if a["group"] == "idle" else tx("Does not interrupt its work")
        top = h - len(text) - 4 - len(prompt)
        self.zones = []  # what is under the question does not react
        for y in range(max(0, top), self.win.getmaxyx()[0]):
            self.win.move(y, 0)
            self.win.clrtoeol()
        color = BAD if stop else WAIT if permit else HEAD
        what = tx("STOP: ") if stop else tx("PERMISSION: ") if permit else tx("MESSAGE: ")
        for x, part, tint, attr in self.heading(what + shorten(a["name"], max(8, w - 6 - cells(what + at_machine(a)))) + at_machine(a), color, hint, min(w, 150)):
            self.put(top + 1, x, part, tint, attr)
        for i, line in enumerate(text):
            self.put(top + 2 + i, 2, line)
        held, self.said_until = self.said_until, 0  # the keys come first; news of an earlier action wait
        for i, line in enumerate(prompt if ask["sure"] else []):
            self.put(h - 1 - len(prompt) + i, 2, line, color, curses.A_BOLD)
        if permit:
            self.footer(*([(tx("y"), tx("yes, allow")) if ask["read"] else ("↓", tx("read the rest first"))] if ask["request"]["complete"] else []),
                        (tx("n"), tx("no, deny")), ("Esc", tx("decide later")))
        elif ask["sure"]:
            self.footer((tx("y"), tx("yes, stop") if stop else tx("yes, send")), ("Esc", tx("cancel")))
        else:
            self.footer(("Enter", tx("continue")), ("Esc", tx("cancel, keep my text")))
        self.said_until = held

    def help_view(self):
        whole = self.win.getmaxyx()[1]
        two = whole >= 150  # the keys on the left, the words on the right
        w = min(whole // 2, 100) if two else min(whole, 100)
        lines = []
        marks = {tx("Needs you"): "needs", tx("Working"): "working", tx("Waiting"): "waiting", tx("Idle"): "idle"}
        for key, text in HELP:
            if key == tx("GROUPS"):
                words = len(lines)
            if not text:
                lines.append(self.heading(key, HEAD, "", w) if key else [])
            group = marks.get(key)
            if w < PHONE and text:  # the explanation goes below its word
                lines.append([(2, "%s %s" % (MARKS[group], key) if group else key, COLORS[group] if group else 0, curses.A_BOLD)])
                lines += [[(4, part, 0, 0)] for part in self.wrapped(4, text, 9, w)]
                continue
            for i, part in enumerate(self.wrapped(20, text, 4, w)):
                lines.append([(2, ("%s %s" % (MARKS[group], key) if group else key) if i == 0 else "",
                               COLORS[group] if group else 0, curses.A_BOLD), (20, part, 0, 0)])
        if two:
            left, right = lines[:words], lines[words:]
            lines = [(left[i] if i < len(left) else []) + [(x + w, *rest) for x, *rest in (right[i] if i < len(right) else [])]
                     for i in range(max(len(left), len(right)))]
        self.page(lines, ("Esc", tx("back")))

    def name_tab(self):
        """Keep the terminal tab's title telling whether someone waits for the user."""
        needs = sum(a["group"] == "needs" for a in self.view["agents"]) if self.view else 0
        tab = tx("▲ %d waiting for you · whodo") % needs if needs else "whodo"
        if tab != self.tab:
            self.tab = tab
            sys.stdout.write("\x1b]2;%s\x07" % tab)
            sys.stdout.flush()

    def notice_finished(self):
        """An agent that finishes while the screen is open stays in sight for a minute, even if idle ones are hidden."""
        now = {a["id"]: a["group"] for a in self.view["agents"]}
        for name, group in now.items():
            if group != "idle":
                self.fresh.pop(name, None)
            elif self.groups.get(name, "idle") != "idle":
                self.fresh[name] = time.monotonic() + 60
        self.groups = now
        self.fresh = {name: until for name, until in self.fresh.items() if name in now and until > time.monotonic()}

    def draw(self):
        if self.data is not self.view:
            self.view = self.data
            self.notice_finished()
        self.zones = []
        self.win.erase()
        h, w = self.win.getmaxyx()
        if self.touch != (w < PHONE):  # only there: with the mouse asked for, a terminal selects text less easily
            self.touch = w < PHONE
            curses.mousemask(curses.BUTTON1_PRESSED | curses.BUTTON4_PRESSED | WHEEL_DOWN if self.touch else 0)
        if w < 32 or h < (12 if w < PHONE else 10):
            self.put(0, 0, tx("Window too small: %d×%d") % (w, h))
            self.put(1, 0, tx("Needs at least 32×12"))
            self.put(2, 0, tx("Enlarge it or press q"))
        elif self.help:
            self.help_view()
        elif self.view and self.summary:
            self.summary_view()
        elif self.view is None:
            self.put(0, 2, tx("MY AGENTS"), HEAD, curses.A_BOLD)
            if self.error and self.closed:
                self.put(2, 2, MARKS["idle"], DIM)
                self.put(2, 4, tx("Paseo is not running"), 0, curses.A_BOLD)
                y = 3
                for text, color in ((tx("Open the Paseo app, or run: paseo start"), 0), (tx("Your agents appear here as soon as it is up."), DIM)):
                    for line in self.wrapped(4, text, 3):
                        self.put(y, 4, line, color)
                        y += 1
                self.footer(("q", tx("quit")))
            else:
                for i, line in enumerate(self.wrapped(2, "! " + self.problem if self.error else tx("Looking at your agents…"), 4)):
                    self.put(2 + i, 2, line, BAD if self.error else 0)
                self.footer(*([("r", tx("try again"))] if self.error else []), ("q", tx("quit")))
        else:
            if self.detail:
                now = next((a for a in self.view["agents"] + self.view["others"] if a["id"] == self.selected), None)
                if now is None and "group" not in self.detail:
                    now = dict(self.detail, cpu=0, jobs=[])  # a load that calmed down leaves the list
                self.detail = now
                self.place = next((i for i, row in enumerate(self.rows()) if row["id"] == self.selected), self.place)
            if self.detail:
                self.detail_view(self.detail)
            else:
                ids = [a["id"] for a in self.rows()]
                if not self.moved:
                    self.selected = ids[0] if ids else None
                elif self.selected not in ids:  # it disappeared: go on with its neighbor
                    self.selected = ids[min(self.place, len(ids) - 1)] if ids else None
                self.place = ids.index(self.selected) if ids else 0
                if w < PHONE:
                    self.card_view()
                else:
                    self.list_view()
            if self.ask:
                self.ask_view()
        self.win.refresh()
        self.name_tab()

    # ---- keys

    def tap(self):
        """The key that a tap or a turn of the wheel stands for, or None."""
        try:
            _, x, y, _, what = curses.getmouse()
        except curses.error:
            return None
        turn = -1 if what & curses.BUTTON4_PRESSED else 1 if what & WHEEL_DOWN else 0
        if turn and (self.detail or self.summary or self.help) and not self.ask:
            self.scroll = max(0, self.scroll + 3 * turn)
            return curses.KEY_RESIZE  # just draw again
        if turn:
            return curses.KEY_DOWN if turn > 0 else curses.KEY_UP
        hit = next((zone[3] for zone in self.zones if zone[0] == y and zone[1] <= x < zone[2]), None)
        if isinstance(hit, tuple):  # a row: select it and open its details
            self.selected, self.moved, self.typing = hit[1], True, False
            return "\n"
        return hit

    def type(self, key):
        if key in ("\n", "\r", curses.KEY_ENTER):
            self.typing = False
        elif key == "\x1b":
            self.typing, self.query = False, ""
        elif key in ("\x7f", "\b", curses.KEY_BACKSPACE):
            self.query = self.query[:-1]
        elif isinstance(key, str) and key.isprintable():
            self.query += key

    def move(self, step):
        self.moved = True
        rows = self.rows()
        if rows:
            at = next((i for i, a in enumerate(rows) if a["id"] == self.selected), 0)
            row = rows[min(len(rows) - 1, max(0, at + step))]
            self.selected = row["id"]
            if self.detail:
                self.detail, self.scroll = row, 0

    def prepare(self, kind):
        row = self.detail or next((a for a in self.rows() if a["id"] == self.selected), None)
        if not row or "group" not in row:
            self.say(tx("Select an agent first"), False)
        elif row.get("alone"):
            self.say(tx("It runs outside Paseo, so you can only talk to it in its own terminal. Press p to go there"), False, 4)
        elif kind == "stop" and row["group"] == "idle":
            self.say(tx("It is not running"), False)
        elif kind == "permit":
            waiting = self.requests(row)
            if waiting:  # the request is fixed here too: the answer can only reach the one on the screen
                self.ask = dict(kind=kind, agent=row, request=waiting[0], place=" · 1 / %d" % len(waiting) if len(waiting) > 1 else "",
                                top=0, read=False, sure=True, at=time.monotonic())
            else:
                self.say(tx("It asks a question. Press p to answer it in Paseo") if self.asks_more(row)
                         else tx("It is not asking for permission"), False)
        else:  # the agent is fixed here, whatever the list does meanwhile
            kept = ""
            if kind == "message" and self.draft and self.draft[0] == self.whose(row):
                kept, self.draft = self.draft[1], None  # it lives in the question now
            self.ask = dict(kind=kind, agent=row, text=kept, sure=kind == "stop", at=time.monotonic())

    def visit(self):
        """Open the selected agent in the Paseo app, or bring its terminal to the front."""
        row = self.detail or next((a for a in self.rows() if a["id"] == self.selected), None)
        if not row or "group" not in row:
            self.say(tx("Select an agent first"), False)
            return
        if row.get("alone"):
            if row.get("machine", tx("here")) != tx("here"):
                self.say(tx("It runs in a terminal on %s") % row["machine"], False, 4)
                return

            def go():
                there, place = go_to(row["pid"])
                self.say((tx("In front now: %s") if there else tx("It runs in %s")) % place, there, 5 if there else 12)
            threading.Thread(target=go, args=(), daemon=True).start()
            return
        # The link is made here, so another machine cannot have anything else opened.
        link = "paseo://h/%s/agent/%s" % tuple(urllib.parse.quote(part, safe="") for part in (row["server"], row["full"]))
        try:
            if not row["server"]:
                raise OSError
            opener = subprocess.Popen(["open" if MAC else "xdg-open", link], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                      stderr=subprocess.DEVNULL, start_new_session=True)
        except OSError:
            self.say(tx("Could not open Paseo on this computer"), False, 4)
            return
        text = tx("Opening in Paseo: ") + row["name"]
        self.say(text, seconds=3)

        def check():
            try:
                failed = opener.wait(10) != 0
            except subprocess.TimeoutExpired:  # xdg-open may last as long as the app
                failed = False
            if failed and self.said == text:  # not over news of a later key
                self.say(tx("Could not open Paseo on this computer"), False, 4)
        threading.Thread(target=check, args=(), daemon=True).start()

    def answer(self, key):
        """A key while a message, stop or permission is being prepared."""
        ask = self.ask
        if key == "\x1b":
            if ask["kind"] == "message":
                self.draft = self.whose(ask["agent"]), ask["text"]
            self.ask = None
            self.say(tx("Cancelled, nothing was sent") if ask["kind"] == "message" else
                     tx("Nothing decided, the agent keeps waiting") if ask["kind"] == "permit" else tx("Cancelled, the agent keeps working"))
        elif ask["kind"] == "permit":
            if key in MOVES or key in SCROLLS:
                page = max(1, self.size()[0] - 10)  # a page at most, so that no part is jumped over
                ask["top"] += max(-page, min(page, MOVES[key] if key in MOVES else SCROLLS[key]))
            elif time.monotonic() - ask["at"] > 0.5 and (key in (tx("n"), tx("n").upper()) or
                                                         ask["read"] and key in (tx("y"), tx("y").upper())):
                self.ask, ask["allow"] = None, key in (tx("y"), tx("y").upper())
                self.answered.add(self.whose(ask["agent"], ask["request"]["id"]))  # not asked again while Paseo still lists it
                self.say(tx("Sending…"))
                threading.Thread(target=self.carry_out, args=(ask,), daemon=True).start()
        elif ask["sure"]:
            # Keys right after the question are the rest of a paste, not an answer.
            if key in (tx("y"), tx("y").upper()) and time.monotonic() - ask["at"] > 0.5:
                self.ask = None
                self.say(tx("Sending…") if ask["kind"] == "message" else tx("Stopping…"))
                threading.Thread(target=self.carry_out, args=(ask,), daemon=True).start()
        elif key in ("\n", "\r", curses.KEY_ENTER):
            more = self.waiting()
            if more is not None:  # a line break inside pasted text, not the user's Enter
                ask["text"] += " "
                self.answer(more)
            elif ask["text"].strip():
                ask.update(sure=True, at=time.monotonic())
        elif key in ("\x7f", "\b", curses.KEY_BACKSPACE):
            ask["text"] = ask["text"][:-1]
        elif key == "\x17":  # Ctrl+W, Ctrl+U: delete a word, everything
            ask["text"] = re.sub(r"\S*\s*$", "", ask["text"])
        elif key == "\x15":
            ask["text"] = ""
        elif isinstance(key, str) and key.isprintable():
            ask["text"] += key

    def waiting(self):
        """A key that is already there, or None."""
        self.win.timeout(20)
        try:
            return self.win.get_wch()
        except curses.error:
            return None
        finally:
            self.win.timeout(250)

    def carry_out(self, ask):
        agent = ask["agent"]
        # steer joins a running turn; Paseo's default would cut it off.
        cmd = (["paseo", "stop", agent["full"]] if ask["kind"] == "stop" else
               ["paseo", "permit", "allow" if ask["allow"] else "deny", agent["full"], ask["request"]["id"]] if ask["kind"] == "permit" else
               ["paseo", "send", "--no-wait", "--behavior", "steer", "--prompt=" + ask["text"].strip(), agent["full"]])
        where = agent.get("machine", tx("here"))
        done = act(cmd) if where == tx("here") else self.machines[where].act(cmd)
        # A failure stays until the next key, so it cannot go unseen.
        if ask["kind"] == "permit":
            if not done:
                self.answered.discard(self.whose(agent, ask["request"]["id"]))
            self.say((tx("Allowed: ") if ask["allow"] else tx("Denied: ")) + agent["name"] if done else
                     tx("Could not answer %s. If it still asks, press a to try again") % agent["name"], done, 4 if done else 1e9)
        elif ask["kind"] == "stop":
            self.say(tx("Stopped: ") + agent["name"] if done else
                     tx("Could not stop %s. It may still be running, press x to try again") % agent["name"], done, 4 if done else 1e9)
        else:
            if not done:
                self.draft = self.whose(agent), ask["text"]
            self.say(tx("Message sent: ") + agent["name"] if done else
                     tx("Message not sent: %s. Your text is kept, press m to try again") % agent["name"], done, 4 if done else 1e9)
        self.collector.listed_at = None  # ask Paseo itself what came of it
        self.wake.set()

    def press(self, key):
        """Handle one key; False quits."""
        if key != curses.KEY_RESIZE:
            self.welcome = False
            self.away = self.absent()
            self.kept["last"] = time.time()
            if self.said_until > time.monotonic() + 1000:
                self.said_until = 0
        if self.ask:
            self.answer(key)
        elif self.typing:
            self.type(key)
        elif key in ("q", "Q"):
            if not (self.help or self.summary or self.detail):
                return False
            if self.help:
                self.help = False
            elif self.summary:
                self.summary = None
            else:
                self.detail = None
            self.scroll = 0
        elif (self.help or self.detail or self.summary) and key in SCROLLS:
            page = max(1, self.win.getmaxyx()[0] - 3)
            self.scroll += max(-page, min(page, SCROLLS[key])) if abs(SCROLLS[key]) == 10 else SCROLLS[key]
        elif self.help:
            if key in MOVES:
                self.scroll += MOVES[key]
            elif key != curses.KEY_RESIZE:
                self.help, self.scroll = False, 0
        elif key == "?":
            self.help, self.scroll = True, 0
        elif self.summary:
            if key in MOVES:
                self.scroll += MOVES[key]
            elif key != curses.KEY_RESIZE:
                self.summary, self.scroll = None, 0
        elif key in ("l", "L"):
            # Every text is chosen at the start, so the program starts itself again in the other language.
            self.restart = "en" if LANG == "tr" else "tr"
            self.keep(lang=self.restart)
            return False
        elif key in ("r", "R"):
            self.collector.listed_at = None
            self.wake.set()
            for machine in self.machines.values():
                machine.retry.set()
            self.say(tx("Refreshing"))
        elif key in ("n", "N"):
            self.keep(alerts=not self.kept["alerts"])
            self.say(tx("Notifications on: you will hear when an agent needs you") if self.kept["alerts"] else tx("Notifications off"))
        elif self.view is None:
            pass
        elif key in ("a", "A", "m", "M", "x", "X"):
            self.prepare(dict(a="permit", m="message", x="stop")[key.lower()])
        elif key in ("p", "P"):
            self.visit()
        elif key in ("o", "O"):
            self.summary, self.away, self.scroll = self.away or time.time() - 3600, None, 0
        elif key in ("\n", "\r", curses.KEY_ENTER):
            self.moved, self.scroll = True, 0
            self.detail = None if self.detail else next((a for a in self.rows() if a["id"] == self.selected), None)
        elif key in ("\x1b", curses.KEY_LEFT):
            if self.detail:
                self.detail = None
            else:
                self.query = ""
        elif key in MOVES:
            self.move(MOVES[key])
        elif key in SCROLLS:
            self.move(SCROLLS[key])
        elif not self.detail:
            if key == "/":
                self.typing, self.query = True, ""
            elif key in ("s", "S"):
                self.keep(sort=(self.kept["sort"] + 1) % len(SORTS))
                self.say(tx("Sorted by ") + SORTS[self.kept["sort"]][0])
            elif key in ("b", "B", "i", "I"):
                self.keep(idle=not self.kept["idle"])
                if not self.kept["idle"]:
                    self.fresh.clear()
                    held, self.moved = self.moved, False  # being selected alone does not keep one in sight now
                    self.moved = held and any(a["id"] == self.selected for a in self.rows())
                self.say(tx("Showing all idle agents") if self.kept["idle"] else tx("Showing only the latest results"))
        return True

    def say(self, text, well=True, seconds=1.5):
        self.said, self.said_well, self.said_until = text, well, time.monotonic() + seconds

    def keep(self, **choice):
        self.kept.update(choice)
        save_state(dict(choice, last=self.kept["last"]))

    def loop(self):
        seen = None
        while True:
            now = self.version, self.stale(), self.said, time.monotonic() < self.said_until
            if seen != now:
                seen = now
                self.draw()
            try:
                key = self.win.get_wch()
            except curses.error:  # no key within the timeout
                continue
            if key == curses.KEY_MOUSE:
                key = self.tap()
                if key is None:
                    continue
            if not self.press(key):
                return
            seen = None


PHONE = 76  # columns under which the list becomes cards
SPLIT = 140  # columns from which the selected row's details stand beside the list
WHEEL_DOWN = getattr(curses, "BUTTON5_PRESSED", curses.REPORT_MOUSE_POSITION)  # what the old curses of macOS calls it
MOVES = {curses.KEY_UP: -1, curses.KEY_DOWN: 1, "k": -1, "j": 1}
SCROLLS = {curses.KEY_PPAGE: -10, curses.KEY_NPAGE: 10, curses.KEY_HOME: -10**6, curses.KEY_END: 10**6,
           "g": -10**6, "G": 10**6, " ": 10}


RELAUNCH = []  # what starts this program again, if it is not this file


def plain(s):
    lines = ["%s: %s: %s" % (tx("URGENT") if urgent else tx("Note"), what, text) for urgent, what, text in notices(s)]
    for group, label in GROUPS:
        for a in sorted((a for a in s["agents"] if a["group"] == group), key=SORTS[0][1]):
            lines.append("%-13s  %-10s  %-40s  %-38s  %4s  %7s  %s" % (
                label, a["project"], a["name"], a["doing"], tx("%.0f%%") % a["cpu"], gigabytes(a["mem"]), money(a["usd"]) if a.get("priced", True) else "–"))
    return "\n".join(visible(" ".join(line.split("\n"))) for line in lines)  # names must not steer the terminal


def main():
    args = sys.argv[1:]
    if args in (["-h"], ["--help"]):
        print(__doc__.strip())
        return 0
    if args == ["--version"]:
        print("whodo " + __version__)
        return 0
    if args == ["--init-config"]:
        return write_example()
    adding = args[:1] == ["--add-machine"] and len(args) in (2, 3)
    if args and args != ["--json"] and not adding:
        print("whodo: cannot make sense of: %s\nTry: whodo --help" % " ".join(args), file=sys.stderr)
        return 2
    try:
        read_config()
    except ConfigError as e:
        print("whodo: %s\n%s" % (tx("Problem in %s") % CONFIG, e), file=sys.stderr)
        return 2
    if adding:
        try:
            return add_machine(*args[1:])
        except KeyboardInterrupt:
            return 130
    collector = Collector()
    machines = [Machine(**m) for m in RULES["machine"]]
    if args or not (sys.stdout.isatty() and sys.stdin.isatty()):
        try:
            collector.snapshot()
            collector.costed = 2
            wait([collector.asking], timeout=15)  # the subscriptions
            s = collector.snapshot()
        except Closed:
            print("%s. %s" % (tx("Paseo is not running"), tx("Open the Paseo app, or run: paseo start")), file=sys.stderr)
            return 1
        except FileNotFoundError:
            print(tx("Neither Paseo nor omp was found. Install one of them first."), file=sys.stderr)
            return 1
        except (RuntimeError, OSError, ValueError, subprocess.TimeoutExpired):
            print(tx("Paseo is not responding."), file=sys.stderr)
            return 1
        print(json.dumps(s, ensure_ascii=False, indent=1) if args else plain(s))
        return 0
    try:
        locale.setlocale(locale.LC_ALL, "")
    except locale.Error:  # the user's, brought along by ssh, is not installed here
        for name in ("C.UTF-8", "en_US.UTF-8"):
            try:
                locale.setlocale(locale.LC_ALL, name)
                break
            except locale.Error:
                pass
    os.environ.setdefault("ESCDELAY", "25")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))  # leaves the terminal as it was
    try:
        light = light_background()

        def show(win):
            screen = Screen(win, collector, light, [m.start() for m in machines])
            try:
                screen.loop()
            finally:
                screen.keep()  # remembers when the user last looked
            return screen.restart
        sys.stdout.write("\x1b[22;0t")  # save the tab's title
        sys.stdout.flush()
        try:
            restart = curses.wrapper(show)
        except curses.error as e:
            print("whodo: %s" % (tx("This terminal (TERM=%s) cannot show the screen: %s. For a plain list: whodo | cat") % (os.environ.get("TERM", ""), e)), file=sys.stderr)
            return 1
        finally:
            sys.stdout.write("\x1b[23;0t")
            sys.stdout.flush()
        if restart:
            os.environ["WHODO_LANG"] = restart
            os.execv(sys.executable, RELAUNCH or [sys.executable, os.path.abspath(__file__)])
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())

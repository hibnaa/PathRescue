import { createContext, useContext } from "react";

const en = {
  "nav.overview": "Overview", "nav.check": "Scan", "nav.links": "Broken links", "nav.preview": "Repair preview",
  "nav.repairs": "Repairs & backups", "nav.moves": "Move history", "nav.apps": "Applications & adapters",
  "nav.settings": "Settings", "nav.diagnostics": "Diagnostics", "nav.label": "Sections",
  "cancel": "Cancel", "close": "Close", "browse": "Browse…", "remove": "Remove", "add_folder": "Add folder…", "add_file": "Add file…",
  "show_in_explorer": "Show in Explorer", "loading": "Loading…", "never": "never", "none": "None",

  "overview.first": "Choose where your files live",
  "overview.first_text": "PathRescue builds a local index of the folders you choose. It uses it to find out where things went. Nothing leaves this computer.",
  "overview.ok": "No broken links found", "overview.ok_text": "Every path your applications refer to exists.",
  "overview.broken": "{n} broken {n:link:links}", "overview.broken_text": "{v} of them {v:has:have} a verified new location.",
  "overview.none_verified": "None of them has a verified new location. Compare the suggestions yourself.",
  "overview.unchecked": "Ready to check", "overview.unchecked_text": "The last check found {n} broken {n:link:links}. Check again to review them.",
  "overview.unchecked_first": "Read your applications' settings and find paths that no longer exist.",
  "overview.check": "Check now", "overview.review": "Review broken links", "overview.last": "Last check",
  "overview.indexed": "Indexed items", "overview.folders": "Folders searched", "overview.moves": "Recorded moves",
  "overview.watch": "Following moves", "overview.watch_on": "On, while PathRescue is open", "overview.watch_off": "Off",
  "overview.apps": "By application", "overview.app": "Application", "overview.refs": "References", "overview.bad": "Broken",
  "interrupted.title": "A repair was interrupted", "interrupted.text": "PathRescue or Windows stopped in the middle of a repair of {app}. Restore the original files before repairing anything else.",
  "interrupted.action": "Restore original files",

  "app.shortcuts": "Windows shortcuts", "app.json": "JSON files", "app.yaml": "YAML files", "app.toml": "TOML files", "app.ini": "INI files", "app.xml": "XML files", "app.lines": "Playlists", "app.jetbrains": "Android Studio and JetBrains IDEs",

  "check.title": "Scan", "check.intro": "A scan updates the index, reads the selected applications and looks for missing paths. It changes nothing.",
  "check.apps": "Applications to read", "check.folders": "Folders to search for moved files", "check.no_folders": "No folders yet. Without them, only recorded moves can be found.",
  "check.start": "Start scan", "check.full": "Read every folder again, even if it looks unchanged", "check.pause": "Pause", "check.resume": "Resume",
  "check.indexing": "Updating the index", "check.reading": "Reading {app}", "check.checking": "Checking paths", "check.matching": "Looking for new locations",
  "check.paused": "Paused", "check.entries": "{n} {n:item:items} in {d} {d:folder:folders}, {u} unchanged", "check.done": "Scan finished", "check.cancelled": "Scan cancelled",
  "check.not_found": "not found on this computer", "check.problems": "Files that could not be read", "check.problems_text": "They were left alone.",

  "links.title": "Broken links", "links.search": "Search paths", "links.app": "Application", "links.level": "Best match", "links.kind": "Type", "links.all": "All",
  "links.empty": "Nothing to show", "links.empty_text": "Run a scan first, or change the filters.", "links.count": "{n} shown", "links.approved": "{n} approved",
  "links.approve_verified": "Approve all verified ({n})", "links.clear": "Clear approvals", "links.preview": "Preview repair", "links.select": "Select a link to see where it may have gone.",
  "links.offline": "Drive or server not available", "links.offline_text": "PathRescue cannot tell whether this path still exists. Connect the drive and scan again, or choose a new location yourself.",
  "links.used_by": "Referred to by", "links.more_places": "and {n} more {n:place:places}", "links.candidates": "Possible new locations", "links.no_candidates": "No similar item found",
  "links.no_candidates_text": "It may have been deleted, or it is outside the indexed folders. Add its folder in Settings, or choose the location yourself.",
  "links.ambiguous": "The best matches are almost equally likely. Compare them before you choose.", "links.why": "Why this location",
  "links.manual": "Choose another location", "links.manual_label": "New location", "links.manual_missing": "This path does not exist.", "links.manual_kind": "This is a file, but a folder is needed.",
  "links.manual_kind_file": "This is a folder, but a file is needed.",
  "links.approve": "Approve this location", "links.unapprove": "Withdraw approval", "links.approved_as": "Approved", "links.also": "Also for the same path in {apps}",
  "links.readonly": "Report only", "links.readonly_text": "PathRescue does not change this reference by itself. You can correct it in the application.",
  "links.not_probability": "Levels follow fixed rules about matching facts. They are not probabilities.", "links.sessions": "{n} {n:session:sessions}", "links.points": "{n} {n:point:points}",
  "links.old": "Missing", "links.new": "New location", "links.back": "Back to list",

  "level.verified": "Verified", "level.strong": "Strong", "level.possible": "Possible", "level.weak": "Weak", "level.none": "No match",
  "level.verified_hint": "Identity is proven by file id, a recorded move or identical content.", "level.strong_hint": "Several independent facts agree and none disagrees.",
  "level.possible_hint": "Some facts agree. Check it yourself.", "level.weak_hint": "Little more than a similar name.",
  "category.session": "Sessions", "category.project": "Projects", "category.shortcut": "Shortcuts", "category.workspace": "Workspaces", "category.config": "Settings files", "category.recent": "Recently opened",

  "fact.move_recorded": "PathRescue recorded this move", "fact.move_inferred": "An equal item appeared elsewhere when this one vanished", "fact.same_file_id": "Same Windows file id",
  "fact.same_content": "Same content", "fact.same_name": "Same name", "fact.same_parents": "Same parent folder names ({d})", "fact.same_size": "Same size", "fact.same_modified": "Same modification time",
  "fact.same_created": "Same creation time", "fact.same_children": "Contains the same items ({d})", "fact.same_files": "Files inside have the same content ({d})", "fact.same_remote": "Same Git remote ({d})", "fact.has_commit": "Contains the recorded Git commit",
  "fact.moved_together": "Its neighbours moved to the same place", "fact.only_match": "Only item with this name", "fact.different_size": "Different size", "fact.different_content": "Different content",
  "fact.different_children": "Different items inside ({d})", "fact.different_remote": "Different Git remote ({d})",

  "preview.title": "Repair preview", "preview.none": "No repair prepared", "preview.none_text": "Approve new locations under Broken links, then preview the repair here.", "preview.go": "Go to broken links",
  "preview.intro": "These are all the changes PathRescue will make. The original files are backed up first, and each application can be restored separately.",
  "preview.summary": "{v} {v:value:values} in {f} {f:file:files}", "preview.apply": "Repair selected", "preview.applying": "Repairing…", "preview.blocked": "Close {p} first. It is running and could overwrite the repair.",
  "preview.recheck": "Check again", "preview.edit": "Edit file", "preview.shortcut": "Edit shortcut", "preview.database": "Update database", "preview.create_folder": "Create folder", "preview.remove_folder": "Remove folder if empty", "preview.move": "Move",
  "preview.times": "{n} {n:time:times}", "preview.hidden": "and {n} more {n:change:changes}", "preview.confirm": "Repair {n} {n:application:applications}?", "preview.confirm_text": "Backups are kept until you delete them. Several files cannot be changed in one indivisible step; if something fails, PathRescue restores the files of that application.",
  "preview.confirm_yes": "Repair", "preview.ok": "{app}: repaired", "preview.failed": "{app}: nothing was changed. {e}", "preview.include": "Include {app}", "preview.nothing": "Nothing to change", "preview.to": "to",
  "preview.details": "Show changes",

  "note.kept_existing": "Already exists at the new location and is kept as it is: {a}", "note.shared_session_folder": "Two different projects share this session folder, so it is left alone: {a}",
  "note.name_too_long": "The new path is too long for a session folder: {a}", "note.log_missing": "The session log is missing, so its thread is left alone: {a}", "note.trust_transferred": "Codex will treat the new location as trusted, like the old one.",

  "repairs.title": "Repairs & backups", "repairs.empty": "No repairs yet", "repairs.empty_text": "Every repair appears here with its backup.", "repairs.restore": "Restore", "repairs.restore_n": "Restore selected ({n})", "repairs.forget": "Delete backup",
  "repairs.confirm": "Restore the original files?", "repairs.confirm_text": "References will point to the old locations again. Changes that applications made since then are kept where possible.",
  "repairs.forget_confirm": "Delete this backup?", "repairs.forget_text": "The repair stays, but it can no longer be undone.", "repairs.files": "{n} {n:file:files}", "repairs.backup": "Backup {s}", "repairs.select": "Select repair of {app}",
  "repairs.restored": "Original files restored", "repairs.conflict": "Some files changed since the repair and were left as they are", "repairs.show_files": "Changed files",
  "state.prepared": "Not started", "state.committed": "Repaired", "state.incomplete": "Interrupted", "state.rolled_back": "Restored", "state.conflicted": "Partly restored", "state.damaged": "Backup damaged", "repairs.damaged": "The records of this repair fail their checksum, so PathRescue will not restore from them. The copies are in the backups folder of PathRescue's data.",

  "moves.title": "Move history", "moves.empty": "No moves recorded", "moves.empty_text": "PathRescue notices moves in indexed folders at the next scan, or while following moves is on.", "moves.clear": "Clear history", "moves.clear_confirm": "Clear the move history?",
  "moves.clear_text": "Links to files that moved in the past may then be harder to repair.", "moves.method.file_id": "By file id", "moves.method.journal": "By change journal", "moves.method.inferred": "Inferred", "moves.cross": "other drive", "moves.found": "{n} {n:move:moves} detected",
  "moves.inferred_hint": "Moves to another drive are a copy and a delete. PathRescue can only infer them.",

  "apps.title": "Applications & adapters", "apps.builtin": "Built-in", "apps.custom": "Added by you", "apps.custom_text": "Adapters are plain TOML files that describe where an application keeps paths. They cannot run code, and they stay off until you turn them on.",
  "apps.open": "Open adapter folder", "apps.reload": "Reload", "apps.detected": "Detected", "apps.missing": "Not found", "apps.not_set_up": "Not set up", "apps.repair": "Can repair", "apps.scan_only": "Reports only", "apps.verified": "Data layout verified with {v}", "apps.unverified": "No verified version stated",
  "apps.enable": "Use {app}", "apps.problems": "Adapters that could not be loaded", "apps.no_custom": "No adapters added.", "apps.files_needed": "Choose files or folders in Settings",

  "settings.title": "Settings", "settings.appearance": "Appearance", "settings.theme": "Theme", "settings.theme.system": "Same as Windows", "settings.theme.light": "Light", "settings.theme.dark": "Dark", "settings.language": "Language", "settings.language.system": "Same as Windows",
  "settings.folders": "Folders", "settings.roots": "Search and follow", "settings.roots_text": "Moved files are only found inside these folders.", "settings.excludes": "Folder names to skip", "settings.excludes_text": "One name per line.",
  "settings.shortcuts": "Additional shortcut folders", "settings.shortcuts_text": "Desktop, Start menu and taskbar are always included.", "settings.configs": "Settings files to inspect", "settings.configs_text": "JSON, YAML, TOML, INI and XML files in these places are searched for missing paths.",
  "settings.edit": "Allow repairs in these files", "settings.edit_text": "Only values that are a complete path are changed, and only after you approve each one.", "settings.watching": "Following moves", "settings.watch": "Follow moves while PathRescue is open",
  "settings.watch_text": "Reads the Windows change journal. No administrator rights are needed. Moves made while PathRescue was closed are picked up afterwards.", "settings.background": "Keep following in the background", "settings.background_text": "A small process stays in the notification area after the window is closed and starts when you sign in. It tells you about newly broken links and never repairs anything by itself.", "settings.interval": "Check every (seconds)", "settings.network": "Check network paths", "settings.network_text": "Unreachable servers can make a scan slow.",
  "settings.saved": "Settings saved",

  "diagnostics.title": "Diagnostics", "diagnostics.text": "This report contains counts, versions and error codes. File names, paths and session contents are left out, so you can attach it to a bug report. Read it before you share it.", "diagnostics.copy": "Copy report", "diagnostics.copied": "Report copied", "diagnostics.drives": "Drives",
  "diagnostics.ids": "keeps file ids", "diagnostics.no_ids": "no permanent file ids",

  "error.in_use": "The file is in use. Close the application that uses it and try again.", "error.changed": "The file changed after the preview was made. Create a new preview.", "error.parse": "The file is damaged or not in the expected format, so it was not touched.",
  "error.unsupported": "This data layout is not supported, so it was not touched.", "error.db": "The database could not be read.", "error.io": "Windows did not allow access to the file.", "error.refused": "PathRescue stopped for safety.", "error.unknown": "Something unexpected happened.", "error.details": "Details",
};

export type Key = keyof typeof en;

const tr: Record<Key, string> = {
  "nav.overview": "Genel bakış", "nav.check": "Tarama", "nav.links": "Bozuk bağlantılar", "nav.preview": "Onarım önizlemesi",
  "nav.repairs": "Onarımlar ve yedekler", "nav.moves": "Taşıma geçmişi", "nav.apps": "Uygulamalar ve adapter'lar",
  "nav.settings": "Ayarlar", "nav.diagnostics": "Tanılama", "nav.label": "Bölümler",
  "cancel": "Vazgeç", "close": "Kapat", "browse": "Gözat…", "remove": "Kaldır", "add_folder": "Klasör ekle…", "add_file": "Dosya ekle…",
  "show_in_explorer": "Gezginde göster", "loading": "Yükleniyor…", "never": "hiç", "none": "Yok",

  "overview.first": "Dosyalarının nerede durduğunu seç",
  "overview.first_text": "PathRescue, seçtiğin klasörlerin yerel bir dizinini oluşturur ve taşınanların nereye gittiğini bununla bulur. Hiçbir bilgi bu bilgisayardan çıkmaz.",
  "overview.ok": "Bozuk bağlantı bulunamadı", "overview.ok_text": "Uygulamalarının başvurduğu bütün yollar yerinde.",
  "overview.broken": "{n} bozuk bağlantı", "overview.broken_text": "{v} tanesinin yeni konumu doğrulandı.",
  "overview.none_verified": "Hiçbirinin yeni konumu doğrulanamadı. Önerileri kendin karşılaştır.",
  "overview.unchecked": "Taramaya hazır", "overview.unchecked_text": "Son taramada {n} bozuk bağlantı bulundu. İncelemek için yeniden tara.",
  "overview.unchecked_first": "Uygulamalarının ayarlarını okuyup artık var olmayan yolları bul.",
  "overview.check": "Şimdi tara", "overview.review": "Bozuk bağlantıları incele", "overview.last": "Son tarama",
  "overview.indexed": "Dizindeki öğeler", "overview.folders": "Aranan klasörler", "overview.moves": "Kayıtlı taşımalar",
  "overview.watch": "Taşıma takibi", "overview.watch_on": "PathRescue açıkken etkin", "overview.watch_off": "Kapalı",
  "overview.apps": "Uygulamalara göre", "overview.app": "Uygulama", "overview.refs": "Başvuru", "overview.bad": "Bozuk",
  "interrupted.title": "Bir onarım yarıda kaldı", "interrupted.text": "{app} onarılırken PathRescue veya Windows durdu. Başka bir onarımdan önce özgün dosyaları geri yükle.",
  "interrupted.action": "Özgün dosyaları geri yükle",

  "app.shortcuts": "Windows kısayolları", "app.json": "JSON dosyaları", "app.yaml": "YAML dosyaları", "app.toml": "TOML dosyaları", "app.ini": "INI dosyaları", "app.xml": "XML dosyaları", "app.lines": "Çalma listeleri", "app.jetbrains": "Android Studio ve JetBrains IDE'leri",

  "check.title": "Tarama", "check.intro": "Tarama dizini günceller, seçili uygulamaları okur ve eksik yolları arar. Hiçbir şeyi değiştirmez.",
  "check.apps": "Okunacak uygulamalar", "check.folders": "Taşınan dosyaların aranacağı klasörler", "check.no_folders": "Henüz klasör yok. Klasör eklemezsen yalnızca kayıtlı taşımalar bulunabilir.",
  "check.start": "Taramayı başlat", "check.full": "Değişmemiş görünen klasörleri de yeniden oku", "check.pause": "Duraklat", "check.resume": "Sürdür",
  "check.indexing": "Dizin güncelleniyor", "check.reading": "{app} okunuyor", "check.checking": "Yollar denetleniyor", "check.matching": "Yeni konumlar aranıyor",
  "check.paused": "Duraklatıldı", "check.entries": "{d} klasörde {n} öğe, {u} klasör değişmemiş", "check.done": "Tarama tamamlandı", "check.cancelled": "Tarama iptal edildi",
  "check.not_found": "bu bilgisayarda bulunamadı", "check.problems": "Okunamayan dosyalar", "check.problems_text": "Bu dosyalara dokunulmadı.",

  "links.title": "Bozuk bağlantılar", "links.search": "Yollarda ara", "links.app": "Uygulama", "links.level": "En iyi eşleşme", "links.kind": "Tür", "links.all": "Tümü",
  "links.empty": "Gösterilecek bir şey yok", "links.empty_text": "Önce bir tarama yap veya filtreleri değiştir.", "links.count": "{n} bağlantı", "links.approved": "{n} onaylandı",
  "links.approve_verified": "Doğrulananların tümünü onayla ({n})", "links.clear": "Onayları kaldır", "links.preview": "Onarımı önizle", "links.select": "Nereye gitmiş olabileceğini görmek için bir bağlantı seç.",
  "links.offline": "Sürücü veya sunucu erişilebilir değil", "links.offline_text": "PathRescue bu yolun hâlâ var olup olmadığını bilemez. Sürücüyü bağlayıp yeniden tara veya yeni konumu kendin seç.",
  "links.used_by": "Başvuran yerler", "links.more_places": "ve {n} yer daha", "links.candidates": "Olası yeni konumlar", "links.no_candidates": "Benzer bir öğe bulunamadı",
  "links.no_candidates_text": "Silinmiş veya dizine alınan klasörlerin dışında olabilir. Klasörünü Ayarlar'dan ekle veya konumu kendin seç.",
  "links.ambiguous": "En iyi eşleşmeler birbirine çok yakın. Seçmeden önce karşılaştır.", "links.why": "Neden bu konum",
  "links.manual": "Başka bir konum seç", "links.manual_label": "Yeni konum", "links.manual_missing": "Bu yol yok.", "links.manual_kind": "Bu bir dosya, oysa klasör gerekiyor.",
  "links.manual_kind_file": "Bu bir klasör, oysa dosya gerekiyor.",
  "links.approve": "Bu konumu onayla", "links.unapprove": "Onayı geri al", "links.approved_as": "Onaylandı", "links.also": "Aynı yol için şurada da uygula: {apps}",
  "links.readonly": "Yalnızca bildirim", "links.readonly_text": "PathRescue bu başvuruyu kendisi değiştirmez. Uygulamanın içinden düzeltebilirsin.",
  "links.not_probability": "Seviyeler, eşleşen bilgilere ilişkin sabit kurallara dayanır; olasılık değildir.", "links.sessions": "{n} oturum", "links.points": "{n} puan",
  "links.old": "Eksik", "links.new": "Yeni konum", "links.back": "Listeye dön",

  "level.verified": "Doğrulandı", "level.strong": "Güçlü", "level.possible": "Olası", "level.weak": "Zayıf", "level.none": "Eşleşme yok",
  "level.verified_hint": "Dosya kimliği, kayıtlı bir taşıma veya aynı içerik kimliği kanıtlıyor.", "level.strong_hint": "Birbirinden bağımsız birkaç bilgi örtüşüyor, çelişen yok.",
  "level.possible_hint": "Bazı bilgiler örtüşüyor. Kendin de denetle.", "level.weak_hint": "Benzer bir addan fazlası yok.",
  "category.session": "Oturumlar", "category.project": "Projeler", "category.shortcut": "Kısayollar", "category.workspace": "Çalışma alanları", "category.config": "Ayar dosyaları", "category.recent": "Son açılanlar",

  "fact.move_recorded": "PathRescue bu taşımayı kaydetti", "fact.move_inferred": "Bu öğe kaybolurken başka yerde eşdeğeri belirdi", "fact.same_file_id": "Aynı Windows dosya kimliği",
  "fact.same_content": "Aynı içerik", "fact.same_name": "Aynı ad", "fact.same_parents": "Aynı üst klasör adları ({d})", "fact.same_size": "Aynı boyut", "fact.same_modified": "Aynı değiştirilme zamanı",
  "fact.same_created": "Aynı oluşturulma zamanı", "fact.same_children": "Aynı öğeleri içeriyor ({d})", "fact.same_files": "İçindeki dosyaların içeriği aynı ({d})", "fact.same_remote": "Aynı Git uzak deposu ({d})", "fact.has_commit": "Kayıtlı Git commit'ini içeriyor",
  "fact.moved_together": "Komşuları da aynı yere taşınmış", "fact.only_match": "Bu ada sahip tek öğe", "fact.different_size": "Boyutu farklı", "fact.different_content": "İçeriği farklı",
  "fact.different_children": "İçindeki öğeler farklı ({d})", "fact.different_remote": "Git uzak deposu farklı ({d})",

  "preview.title": "Onarım önizlemesi", "preview.none": "Hazırlanmış onarım yok", "preview.none_text": "Bozuk bağlantılar bölümünde yeni konumları onayla, ardından onarımı burada önizle.", "preview.go": "Bozuk bağlantılara git",
  "preview.intro": "PathRescue'nun yapacağı bütün değişiklikler burada. Önce özgün dosyalar yedeklenir; her uygulama ayrı ayrı geri yüklenebilir.",
  "preview.summary": "{f} dosyada {v} değer", "preview.apply": "Seçilenleri onar", "preview.applying": "Onarılıyor…", "preview.blocked": "Önce {p} uygulamasını kapat. Şu anda çalışıyor ve onarımın üzerine yazabilir.",
  "preview.recheck": "Yeniden denetle", "preview.edit": "Dosyayı düzenle", "preview.shortcut": "Kısayolu düzenle", "preview.database": "Veritabanını güncelle", "preview.create_folder": "Klasör oluştur", "preview.remove_folder": "Klasör boşsa kaldır", "preview.move": "Taşı",
  "preview.times": "{n} kez", "preview.hidden": "ve {n} değişiklik daha", "preview.confirm": "{n} uygulama onarılsın mı?", "preview.confirm_text": "Yedekler sen silene kadar saklanır. Birden çok dosya tek ve bölünmez bir adımda değiştirilemez; bir sorun çıkarsa PathRescue o uygulamanın dosyalarını geri yükler.",
  "preview.confirm_yes": "Onar", "preview.ok": "{app}: onarıldı", "preview.failed": "{app}: hiçbir şey değişmedi. {e}", "preview.include": "{app} dahil", "preview.nothing": "Değişecek bir şey yok", "preview.to": "hedef",
  "preview.details": "Değişiklikleri göster",

  "note.kept_existing": "Yeni konumda zaten var, olduğu gibi bırakılıyor: {a}", "note.shared_session_folder": "İki farklı proje bu oturum klasörünü paylaşıyor, bu yüzden dokunulmuyor: {a}",
  "note.name_too_long": "Yeni yol bir oturum klasörü için fazla uzun: {a}", "note.log_missing": "Oturum günlüğü eksik, bu yüzden oturuma dokunulmuyor: {a}", "note.trust_transferred": "Codex, eski konum gibi yeni konumu da güvenilir sayacak.",

  "repairs.title": "Onarımlar ve yedekler", "repairs.empty": "Henüz onarım yok", "repairs.empty_text": "Her onarım, yedeğiyle birlikte burada görünür.", "repairs.restore": "Geri yükle", "repairs.restore_n": "Seçilenleri geri yükle ({n})", "repairs.forget": "Yedeği sil",
  "repairs.confirm": "Özgün dosyalar geri yüklensin mi?", "repairs.confirm_text": "Başvurular yeniden eski konumları gösterecek. Uygulamaların o zamandan beri yaptığı değişiklikler mümkün olduğunca korunur.",
  "repairs.forget_confirm": "Bu yedek silinsin mi?", "repairs.forget_text": "Onarım kalır ama artık geri alınamaz.", "repairs.files": "{n} dosya", "repairs.backup": "Yedek {s}", "repairs.select": "{app} onarımını seç",
  "repairs.restored": "Özgün dosyalar geri yüklendi", "repairs.conflict": "Bazı dosyalar onarımdan sonra değişmiş; oldukları gibi bırakıldı", "repairs.show_files": "Değişen dosyalar",
  "state.prepared": "Başlamadı", "state.committed": "Onarıldı", "state.incomplete": "Yarıda kaldı", "state.rolled_back": "Geri yüklendi", "state.conflicted": "Kısmen geri yüklendi", "state.damaged": "Yedek bozuk", "repairs.damaged": "Bu onarımın kayıtları bütünlük denetiminden geçmiyor, bu yüzden PathRescue bunlardan geri yükleme yapmaz. Kopyalar PathRescue verilerinin backups klasöründe.",

  "moves.title": "Taşıma geçmişi", "moves.empty": "Kayıtlı taşıma yok", "moves.empty_text": "PathRescue, dizindeki klasörlerde yapılan taşımaları bir sonraki taramada veya taşıma takibi açıkken fark eder.", "moves.clear": "Geçmişi temizle", "moves.clear_confirm": "Taşıma geçmişi temizlensin mi?",
  "moves.clear_text": "Geçmişte taşınan dosyaların bağlantılarını onarmak zorlaşabilir.", "moves.method.file_id": "Dosya kimliğiyle", "moves.method.journal": "Değişiklik günlüğüyle", "moves.method.inferred": "Çıkarım", "moves.cross": "başka sürücü", "moves.found": "{n} taşıma algılandı",
  "moves.inferred_hint": "Başka sürücüye taşıma, kopyalayıp silmektir. PathRescue bunu yalnızca çıkarımla bulabilir.",

  "apps.title": "Uygulamalar ve adapter'lar", "apps.builtin": "Yerleşik", "apps.custom": "Senin eklediklerin", "apps.custom_text": "Adapter'lar, bir uygulamanın yolları nerede sakladığını anlatan düz TOML dosyalarıdır. Kod çalıştıramazlar ve sen açana kadar kapalı kalırlar.",
  "apps.open": "Adapter klasörünü aç", "apps.reload": "Yenile", "apps.detected": "Algılandı", "apps.missing": "Bulunamadı", "apps.not_set_up": "Ayarlanmadı", "apps.repair": "Onarabilir", "apps.scan_only": "Yalnızca bildirir", "apps.verified": "Veri düzeni {v} ile doğrulandı", "apps.unverified": "Doğrulanmış sürüm belirtilmemiş",
  "apps.enable": "{app} kullanılsın", "apps.problems": "Yüklenemeyen adapter'lar", "apps.no_custom": "Eklenmiş adapter yok.", "apps.files_needed": "Ayarlar'dan dosya veya klasör seç",

  "settings.title": "Ayarlar", "settings.appearance": "Görünüm", "settings.theme": "Tema", "settings.theme.system": "Windows ile aynı", "settings.theme.light": "Açık", "settings.theme.dark": "Koyu", "settings.language": "Dil", "settings.language.system": "Windows ile aynı",
  "settings.folders": "Klasörler", "settings.roots": "Aranacak ve izlenecek", "settings.roots_text": "Taşınan dosyalar yalnızca bu klasörlerde bulunur.", "settings.excludes": "Atlanacak klasör adları", "settings.excludes_text": "Her satıra bir ad.",
  "settings.shortcuts": "Ek kısayol klasörleri", "settings.shortcuts_text": "Masaüstü, Başlat menüsü ve görev çubuğu her zaman dahildir.", "settings.configs": "İncelenecek ayar dosyaları", "settings.configs_text": "Bu yerlerdeki JSON, YAML, TOML, INI ve XML dosyalarında eksik yollar aranır.",
  "settings.edit": "Bu dosyalarda onarıma izin ver", "settings.edit_text": "Yalnızca tamamı bir yol olan değerler, sen tek tek onayladıktan sonra değiştirilir.", "settings.watching": "Taşıma takibi", "settings.watch": "PathRescue açıkken taşımaları izle",
  "settings.watch_text": "Windows değişiklik günlüğünü okur. Yönetici yetkisi gerekmez. PathRescue kapalıyken yapılan taşımalar sonradan algılanır.", "settings.background": "Arka planda izlemeyi sürdür", "settings.background_text": "Pencere kapanınca bildirim alanında küçük bir süreç kalır ve oturum açılınca başlar. Yeni bozulan bağlantıları haber verir, kendiliğinden hiçbir şeyi onarmaz.", "settings.interval": "Denetleme aralığı (saniye)", "settings.network": "Ağ yollarını denetle", "settings.network_text": "Erişilemeyen sunucular taramayı yavaşlatabilir.",
  "settings.saved": "Ayarlar kaydedildi",

  "diagnostics.title": "Tanılama", "diagnostics.text": "Bu rapor sayıları, sürümleri ve hata kodlarını içerir. Dosya adları, yollar ve oturum içerikleri yer almaz; hata bildirimine ekleyebilirsin. Paylaşmadan önce oku.", "diagnostics.copy": "Raporu kopyala", "diagnostics.copied": "Rapor kopyalandı", "diagnostics.drives": "Sürücüler",
  "diagnostics.ids": "dosya kimliklerini korur", "diagnostics.no_ids": "kalıcı dosya kimliği yok",

  "error.in_use": "Dosya kullanımda. Onu kullanan uygulamayı kapatıp yeniden dene.", "error.changed": "Dosya önizlemeden sonra değişti. Yeni bir önizleme oluştur.", "error.parse": "Dosya bozuk veya beklenen biçimde değil; dokunulmadı.",
  "error.unsupported": "Bu veri düzeni desteklenmiyor; dokunulmadı.", "error.db": "Veritabanı okunamadı.", "error.io": "Windows dosyaya erişime izin vermedi.", "error.refused": "PathRescue güvenlik nedeniyle durdu.", "error.unknown": "Beklenmeyen bir sorun oluştu.", "error.details": "Ayrıntılar",
};

export const dictionaries = { en, tr };
export type Lang = keyof typeof dictionaries;

export function makeT(lang: Lang) {
  const nf = new Intl.NumberFormat(lang);
  const df = new Intl.DateTimeFormat(lang, { dateStyle: "medium", timeStyle: "short" });
  const t = (key: Key, vars: Record<string, string | number> = {}) =>
    // `{n}` inserts a value; `{n:item:items}` picks a word by number.
    (dictionaries[lang][key] ?? key).replace(/\{(\w+)(?::([^:}]*):([^}]*))?\}/g, (m, k, one, many) => {
      const v = vars[k];
      if (one !== undefined) return v === 1 ? one : many;
      return v === undefined ? m : typeof v === "number" ? nf.format(v) : v;
    });
  return {
    t, lang,
    num: (n: number) => nf.format(n),
    date: (secs: number | null | undefined) => (secs ? df.format(secs * 1000) : t("never")),
    bytes: (n: number) => {
      const units = ["B", "KB", "MB", "GB"];
      let i = 0;
      while (n >= 1024 && i < 3) { n /= 1024; i++; }
      return `${new Intl.NumberFormat(lang, { maximumFractionDigits: i ? 1 : 0 }).format(n)} ${units[i]}`;
    },
  };
}
/** Built-in adapters named after a kind of file are translated; product names are not. */
export const adapterName = (i: I18n, a: { id: string; name: string }) =>
  `app.${a.id}` in dictionaries[i.lang] ? i.t(`app.${a.id}` as Key) : a.name;
export type I18n = ReturnType<typeof makeT>;
export const I18nContext = createContext<I18n>(makeT("en"));
export const useI18n = () => useContext(I18nContext);

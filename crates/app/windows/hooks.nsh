; RedLnx NSIS hooks. The Tauri template includes this file before its pages and
; language tables.
;
; The per-user install folder ($LOCALAPPDATA\RedLnx) is also the app's data
; folder (%LOCALAPPDATA%\redlnx, the same path on a case-insensitive volume):
; runtimes, downloaded models and, by default, catalogs live in it. The app's
; other folder is $APPDATA\redlnx (settings, installer language); earlier
; builds kept the CLIP weights there, which the app moves to the local folder.
;
; - The installer's GUI init refuses a processor without AVX2, then writes the
;   upgrade flag. The template's reinstall page runs the installed version's
;   uninstaller after that, interactively and without /UPDATE; every RedLnx
;   uninstaller skips its data question while the flag exists. The flag goes
;   when the installer window closes.
; - PREINSTALL and PREUNINSTALL close the app (the template's own prompt) and
;   stop the catalog server it started from this folder, whose open files
;   would fail the copy or the removal.
; - POSTINSTALL records the installer language.
; - POSTUNINSTALL, on an interactive uninstall the user started, offers to
;   remove what RedLnx downloaded or rebuilds on its own. Catalogs, styles and
;   settings are never removed.

!define REDLNX_UPGRADE_FLAG "$TEMP\redlnx-upgrade-in-progress.flag"

; Ask the language on every interactive install: by default MUI skips the
; selector once a language is remembered under "Installer Language", so a
; reinstall could never pick another one. Silent installs still skip it.
!define MUI_LANGDLL_ALWAYSSHOW

; Language ids by number: the LANG_* names exist only once the template has
; loaded the languages, after this file.
LangString RedLnxNeedsAvx2 1033 "RedLnx needs a processor with AVX2 (Intel 2013 or later, AMD 2015 or later). The processor of this computer does not support it." ; English
LangString RedLnxNeedsAvx2 1040 "RedLnx richiede un processore con AVX2 (Intel dal 2013, AMD dal 2015). Il processore di questo computer non lo supporta." ; Italian
LangString RedLnxNeedsAvx2 1036 "RedLnx nécessite un processeur avec AVX2 (Intel 2013 ou plus récent, AMD 2015 ou plus récent). Le processeur de cet ordinateur ne le prend pas en charge." ; French
LangString RedLnxNeedsAvx2 1031 "RedLnx benötigt einen Prozessor mit AVX2 (Intel ab 2013, AMD ab 2015). Der Prozessor dieses Computers unterstützt es nicht." ; German
LangString RedLnxNeedsAvx2 2052 "RedLnx 需要支持 AVX2 的处理器（Intel 2013 年及以后，AMD 2015 年及以后）。此计算机的处理器不支持。" ; SimpChinese
LangString RedLnxNeedsAvx2 1046 "O RedLnx requer um processador com AVX2 (Intel de 2013 em diante, AMD de 2015 em diante). O processador deste computador não é compatível." ; PortugueseBR
LangString RedLnxNeedsAvx2 1034 "RedLnx requiere un procesador con AVX2 (Intel desde 2013, AMD desde 2015). El procesador de este equipo no lo admite." ; Spanish
LangString RedLnxNeedsAvx2 1041 "RedLnx には AVX2 対応のプロセッサ（Intel 2013 年以降、AMD 2015 年以降）が必要です。このコンピューターのプロセッサは対応していません。" ; Japanese
LangString RedLnxNeedsAvx2 1042 "RedLnx를 사용하려면 AVX2를 지원하는 프로세서(Intel 2013년 이후, AMD 2015년 이후)가 필요합니다. 이 컴퓨터의 프로세서는 지원하지 않습니다." ; Korean
LangString RedLnxNeedsAvx2 1043 "RedLnx vereist een processor met AVX2 (Intel vanaf 2013, AMD vanaf 2015). De processor van deze computer ondersteunt dit niet." ; Dutch
LangString RedLnxNeedsAvx2 1045 "RedLnx wymaga procesora z AVX2 (Intel od 2013 r., AMD od 2015 r.). Procesor tego komputera go nie obsługuje." ; Polish
LangString RedLnxNeedsAvx2 1049 "Для RedLnx нужен процессор с поддержкой AVX2 (Intel 2013 года и новее, AMD 2015 года и новее). Процессор этого компьютера её не поддерживает." ; Russian
LangString RedLnxNeedsAvx2 1028 "RedLnx 需要支援 AVX2 的處理器（Intel 2013 年及以後，AMD 2015 年及以後）。此電腦的處理器不支援。" ; TradChinese
LangString RedLnxNeedsAvx2 1053 "RedLnx kräver en processor med AVX2 (Intel från 2013, AMD från 2015). Den här datorns processor stöder det inte." ; Swedish
LangString RedLnxNeedsAvx2 1044 "RedLnx krever en prosessor med AVX2 (Intel fra 2013, AMD fra 2015). Prosessoren i denne datamaskinen støtter det ikke." ; Norwegian
LangString RedLnxNeedsAvx2 1054 "RedLnx ต้องใช้โปรเซสเซอร์ที่รองรับ AVX2 (Intel ตั้งแต่ปี 2013, AMD ตั้งแต่ปี 2015) โปรเซสเซอร์ของคอมพิวเตอร์เครื่องนี้ไม่รองรับ" ; Thai
LangString RedLnxNeedsAvx2 1055 "RedLnx, AVX2 destekli bir işlemci gerektirir (Intel 2013 ve sonrası, AMD 2015 ve sonrası). Bu bilgisayarın işlemcisi bunu desteklemiyor." ; Turkish
LangString RedLnxNeedsAvx2 1057 "RedLnx memerlukan prosesor dengan AVX2 (Intel 2013 atau lebih baru, AMD 2015 atau lebih baru). Prosesor komputer ini tidak mendukungnya." ; Indonesian
LangString RedLnxNeedsAvx2 1066 "RedLnx cần bộ xử lý hỗ trợ AVX2 (Intel từ năm 2013, AMD từ năm 2015). Bộ xử lý của máy tính này không hỗ trợ." ; Vietnamese
LangString RedLnxNeedsAvx2 1058 "Для RedLnx потрібен процесор із підтримкою AVX2 (Intel 2013 року й новіші, AMD 2015 року й новіші). Процесор цього комп’ютера її не підтримує." ; Ukrainian
LangString RedLnxNeedsAvx2 1081 "RedLnx के लिए AVX2 वाला प्रोसेसर चाहिए (Intel 2013 या नया, AMD 2015 या नया)। इस कंप्यूटर का प्रोसेसर इसे सपोर्ट नहीं करता।" ; Hindi
LangString RedLnxNeedsAvx2 1025 "يتطلب RedLnx معالجًا يدعم AVX2 (إنتل 2013 أو أحدث، AMD 2015 أو أحدث). معالج هذا الحاسوب لا يدعمه." ; Arabic

LangString RedLnxRemoveAppData 1033 "Also remove the AI engines, models, caches and logs RedLnx downloaded? Catalogs, styles and settings are kept." ; English
LangString RedLnxRemoveAppData 1040 "Rimuovere anche motori IA, modelli, cache e log scaricati da RedLnx? Cataloghi, stili e impostazioni vengono conservati." ; Italian
LangString RedLnxRemoveAppData 1036 "Supprimer aussi les moteurs d'IA, modèles, caches et journaux téléchargés par RedLnx ? Les catalogues, styles et réglages sont conservés." ; French
LangString RedLnxRemoveAppData 1031 "Auch die von RedLnx heruntergeladenen KI-Engines, Modelle, Caches und Protokolle entfernen? Kataloge, Stile und Einstellungen bleiben erhalten." ; German
LangString RedLnxRemoveAppData 2052 "同时删除 RedLnx 下载的 AI 引擎、模型、缓存和日志吗？目录、风格和设置将保留。" ; SimpChinese
LangString RedLnxRemoveAppData 1046 "Remover também os mecanismos de IA, modelos, caches e logs baixados pelo RedLnx? Catálogos, estilos e configurações são mantidos." ; PortugueseBR
LangString RedLnxRemoveAppData 1034 "¿Eliminar también los motores de IA, modelos, cachés y registros descargados por RedLnx? Los catálogos, estilos y ajustes se conservan." ; Spanish
LangString RedLnxRemoveAppData 1041 "RedLnx がダウンロードした AI エンジン、モデル、キャッシュ、ログも削除しますか？カタログ、スタイル、設定は残ります。" ; Japanese
LangString RedLnxRemoveAppData 1042 "RedLnx가 다운로드한 AI 엔진, 모델, 캐시 및 로그도 제거하시겠습니까? 카탈로그, 스타일 및 설정은 유지됩니다." ; Korean
LangString RedLnxRemoveAppData 1043 "Ook de door RedLnx gedownloade AI-engines, modellen, caches en logbestanden verwijderen? Catalogi, stijlen en instellingen blijven behouden." ; Dutch
LangString RedLnxRemoveAppData 1045 "Usunąć także silniki AI, modele, pamięć podręczną i dzienniki pobrane przez RedLnx? Katalogi, style i ustawienia zostaną zachowane." ; Polish
LangString RedLnxRemoveAppData 1049 "Удалить также загруженные RedLnx ИИ-движки, модели, кэши и журналы? Каталоги, стили и настройки сохранятся." ; Russian
LangString RedLnxRemoveAppData 1028 "同時移除 RedLnx 下載的 AI 引擎、模型、快取與記錄檔嗎？目錄、風格與設定會保留。" ; TradChinese
LangString RedLnxRemoveAppData 1053 "Ta även bort AI-motorer, modeller, cacheminnen och loggar som RedLnx har laddat ned? Kataloger, stilar och inställningar behålls." ; Swedish
LangString RedLnxRemoveAppData 1044 "Vil du også fjerne AI-motorer, modeller, hurtigbuffere og logger som RedLnx har lastet ned? Kataloger, stiler og innstillinger beholdes." ; Norwegian
LangString RedLnxRemoveAppData 1054 "ลบเอนจิน AI โมเดล แคช และบันทึกที่ RedLnx ดาวน์โหลดไว้ด้วยหรือไม่ แคตตาล็อก สไตล์ และการตั้งค่าจะยังคงอยู่" ; Thai
LangString RedLnxRemoveAppData 1055 "RedLnx'in indirdiği yapay zeka motorları, modeller, önbellekler ve günlükler de kaldırılsın mı? Kataloglar, stiller ve ayarlar korunur." ; Turkish
LangString RedLnxRemoveAppData 1057 "Hapus juga mesin AI, model, cache, dan log yang diunduh RedLnx? Katalog, gaya, dan pengaturan tetap disimpan." ; Indonesian
LangString RedLnxRemoveAppData 1066 "Xóa luôn các công cụ AI, mô hình, bộ nhớ đệm và nhật ký mà RedLnx đã tải xuống? Danh mục, phong cách và cài đặt được giữ lại." ; Vietnamese
LangString RedLnxRemoveAppData 1058 "Також видалити завантажені RedLnx рушії ШІ, моделі, кеші та журнали? Каталоги, стилі та налаштування збережуться." ; Ukrainian
LangString RedLnxRemoveAppData 1081 "RedLnx द्वारा डाउनलोड किए गए AI इंजन, मॉडल, कैश और लॉग भी हटाएँ? कैटलॉग, स्टाइल और सेटिंग्स बनी रहेंगी।" ; Hindi
LangString RedLnxRemoveAppData 1025 "هل تريد أيضًا إزالة محركات الذكاء الاصطناعي والنماذج وذاكرات التخزين المؤقت والسجلات التي نزّلها RedLnx؟ ستبقى الكتالوجات والأنماط والإعدادات." ; Arabic

; Pushes 0 when the processor lacks AVX2, which the app is built for. Windows
; reports AVX (39) and AVX2 (40) only on builds that know these feature
; numbers; an older build answers 0 to both, so only a system that reports AVX
; and denies AVX2 counts as a refusal.
Function RedLnxHasAvx2
  Push $0
  Push $1
  System::Call 'kernel32::IsProcessorFeaturePresent(i 39) i .r0'
  System::Call 'kernel32::IsProcessorFeaturePresent(i 40) i .r1'
  ${If} $0 <> 0
  ${AndIf} $1 = 0
    StrCpy $0 0
  ${Else}
    StrCpy $0 1
  ${EndIf}
  Pop $1
  Exch $0
FunctionEnd

!define MUI_CUSTOMFUNCTION_GUIINIT RedLnxGuiInit
Function RedLnxGuiInit
  Push $0
  Call RedLnxHasAvx2
  Pop $0
  ${If} $0 = 0
    MessageBox MB_OK|MB_ICONSTOP "$(RedLnxNeedsAvx2)"
    Quit
  ${EndIf}
  ClearErrors
  FileOpen $0 "${REDLNX_UPGRADE_FLAG}" w
  ${IfNot} ${Errors}
    FileClose $0
  ${EndIf}
  Pop $0
FunctionEnd

Function .onGUIEnd
  Delete "${REDLNX_UPGRADE_FLAG}"
FunctionEnd

; Asks every postgres.exe that runs from this folder's postgresql\ for a fast
; shutdown (pg_ctl kill INT; a server child takes it as a query cancel), then
; gives them 30 s to exit. A server the app left running when it was killed
; holds files the copy or the removal must replace.
!macro REDLNX_CATALOG_SERVER_FUNCTION UN
Function ${UN}RedLnxStopCatalogServer
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  StrCpy $5 "$INSTDIR\postgresql\"
  StrLen $6 $5
  StrCpy $7 0
  ${Do}
    StrCpy $3 0
    System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p .r4'
    ${If} $4 P<> -1
      System::Call '*(&l4, i, i, p, i, i, i, i, i, &w260) p .r2'
      System::Call 'kernel32::Process32FirstW(p r4, p r2) i .r0'
      ${DoWhile} $0 <> 0
        System::Call '*$2(i, i, i .r1, p, i, i, i, i, i, &w260 .r0)'
        ${If} $0 == "postgres.exe"
          System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r1) p .r0'
          ${If} $0 P<> 0
            System::Call 'kernel32::QueryFullProcessImageNameW(p r0, i 0, w .s, *i ${NSIS_MAX_STRLEN})'
            System::Call 'kernel32::CloseHandle(p r0)'
            Pop $0
            StrCpy $0 $0 $6
            ${If} $0 == $5
              IntOp $3 $3 + 1
              ${If} $7 = 0
                nsExec::Exec '"$5bin\pg_ctl.exe" kill INT $1'
                Pop $0
              ${EndIf}
            ${EndIf}
          ${EndIf}
        ${EndIf}
        System::Call 'kernel32::Process32NextW(p r4, p r2) i .r0'
      ${Loop}
      System::Free $2
      System::Call 'kernel32::CloseHandle(p r4)'
    ${EndIf}
    ${If} $3 = 0
    ${OrIf} $7 >= 60
      ${Break}
    ${EndIf}
    ${If} $7 = 0
      DetailPrint "Stopping the RedLnx catalog server"
    ${EndIf}
    IntOp $7 $7 + 1
    Sleep 500
  ${Loop}
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro REDLNX_CATALOG_SERVER_FUNCTION ""
!insertmacro REDLNX_CATALOG_SERVER_FUNCTION "un."

; The template closes the app right after the PRE hooks; closing it here first
; lets the catalog server it started be stopped after it. Templates from 2.12
; on take the executable's path and use the Restart Manager; earlier ones take
; its name.
!macro REDLNX_CLOSE_APP_AND_CATALOG_SERVER UN
  !ifmacrodef RestartManager_StartSession
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  !else
    !insertmacro CheckIfAppIsRunning "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  !endif
  Call ${UN}RedLnxStopCatalogServer
!macroend

; What RedLnx downloads or rebuilds on its own: engines, models, compiled
; graphs and camera looks (runtime), logs, previews and caches, enhancer
; plugins, the CLIP weights (local, or still roaming where the app has not
; moved them). Catalogs may sit beside them in the same folder, so nothing is
; removed by a wildcard.
Function un.RedLnxOfferDataRemoval
  ${If} ${FileExists} "$LOCALAPPDATA\redlnx\runtime\*.*"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\redlnx\logs\*.*"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\redlnx\merge-previews\*.*"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\redlnx\dataset_cache\*.*"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\redlnx\plugins\*.*"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\redlnx\models\clip\*.*"
  ${OrIf} ${FileExists} "$APPDATA\redlnx\models\clip\*.*"
    ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(RedLnxRemoveAppData)" IDYES`
      RMDir /r "$LOCALAPPDATA\redlnx\runtime"
      RMDir /r "$LOCALAPPDATA\redlnx\logs"
      RMDir /r "$LOCALAPPDATA\redlnx\merge-previews"
      RMDir /r "$LOCALAPPDATA\redlnx\dataset_cache"
      RMDir /r "$LOCALAPPDATA\redlnx\plugins"
      RMDir /r "$LOCALAPPDATA\redlnx\models\clip"
      RMDir /r "$APPDATA\redlnx\models\clip"
    ${EndIf}
  ${EndIf}
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ; Silent installs have no GUI init: the processor is checked here too.
  Call RedLnxHasAvx2
  Pop $0
  ${If} $0 = 0
    Abort "$(RedLnxNeedsAvx2)"
  ${EndIf}
  !insertmacro REDLNX_CLOSE_APP_AND_CATALOG_SERVER ""
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Delete "${REDLNX_UPGRADE_FLAG}"
  ; The language picked in the installer seeds the app's UI language. The app
  ; reads it only while it has no settings of its own (load_runtime_settings).
  CreateDirectory "$APPDATA\redlnx"
  ClearErrors
  FileOpen $0 "$APPDATA\redlnx\installer-language" w
  IfErrors +3
  FileWrite $0 "$LANGUAGE"
  FileClose $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro REDLNX_CLOSE_APP_AND_CATALOG_SERVER "un."
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} $PassiveMode <> 1
  ${AndIfNot} ${Silent}
  ${AndIfNot} ${FileExists} "${REDLNX_UPGRADE_FLAG}"
    Call un.RedLnxOfferDataRemoval
  ${EndIf}
!macroend

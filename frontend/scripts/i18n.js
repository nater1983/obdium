// App-wide language switcher. Translates the interface chrome (sidebar,
// screen titles, buttons, settings) and drives the trouble-code
// explanation language. Elements opt in with data-i18n="key" (text),
// data-i18n-tip="key" (sidebar tooltip) or data-i18n-ph="key" (placeholder).

import { getExplainLanguage, setExplainLanguage } from "./explain/panel.js";
import { LOCALES, LANGUAGE_ORDER } from "./explain/engine.js";
import { translateSensor } from "./i18n-sensors.js";
import { relabelDashboard, refreshDashboardNote } from "./dashboard.js";

// Notifications and status messages. Keys are the exact English strings
// the frontend or backend produce; regex entries capture variable parts.
const MESSAGES = {
  es: {
    notification: "Notificación",
    "TROUBLE CODES": "Códigos de falla",
    "Scanned for diagnostic trouble codes.": "Búsqueda de códigos de falla completada.",
    "Cleared all pending diagnostic trouble codes.": "Se borraron todos los códigos de falla.",
    "CONNECTED VIA ELM": "Conectado vía ELM",
    "DISCONNECTED FROM ELM": "Desconectado del ELM",
    "PID INDEX": "Índice de PID",
    "Updated list of supported parameter ID's.": "Lista de PID compatibles actualizada.",
    "READINESS TESTS": "Pruebas de preparación",
    "Updated I/M readiness test information.": "Información de preparación I/M actualizada.",
    "VIN DECODING": "Decodificación VIN",
    "VIN Decoder Database": "Base de datos VIN",
    "Connection dropped": "Se perdió la conexión",
    "Connected in demo mode.": "Conectado en modo demo.",
    "Decoded successfully.": "Decodificado correctamente.",
    "VIN length invalid. Must be 17 characters.": "Longitud de VIN no válida. Debe tener 17 caracteres.",
    "Loading local VIN (VPIC) database (SQLite) for the first and only time - please wait before using the VIN decoder.": "Cargando la base de datos VIN local por primera y única vez; espera antes de usar el decodificador.",
    "Successfully loaded local VIN (VPIC) database - you may now decode VINs as expected.": "Base de datos VIN cargada. Ya puedes decodificar VIN.",
    vinDbFailed: "No se pudo cargar la base de datos VIN; la decodificación puede fallar. Reinicia la aplicación.",
    connectedTo: "Conectado al puerto {1} a {2} baudios",
    connectFailed: "No se pudo conectar. Error: {1}",
    checkDigit: "El dígito de control no coincide. Esperado '{1}', encontrado '{2}'",
    invalidChar: "Carácter de VIN no válido '{1}' en la posición {2}. {3}",
    connLabel: "ELM327 conectado vía {port}",
    connNone: "ELM327 no conectado",
    connDetails: "Conectado por el puerto serie {port}",
    connDetailsNone: "Sin conexión establecida",
    demoBar: "Modo demo activo · datos simulados",
    resume: "Reanudar",
  },
  fa: {
    notification: "اعلان",
    "TROUBLE CODES": "کدهای خطا",
    "Scanned for diagnostic trouble codes.": "جستجوی کدهای خطا انجام شد.",
    "Cleared all pending diagnostic trouble codes.": "همه کدهای خطا پاک شدند.",
    "CONNECTED VIA ELM": "اتصال از طریق ELM برقرار شد",
    "DISCONNECTED FROM ELM": "اتصال ELM قطع شد",
    "PID INDEX": "فهرست PID",
    "Updated list of supported parameter ID's.": "فهرست PIDهای پشتیبانی‌شده به‌روزرسانی شد.",
    "READINESS TESTS": "تست‌های آمادگی",
    "Updated I/M readiness test information.": "اطلاعات آمادگی I/M به‌روزرسانی شد.",
    "VIN DECODING": "رمزگشایی VIN",
    "VIN Decoder Database": "پایگاه داده VIN",
    "Connection dropped": "اتصال قطع شد",
    "Connected in demo mode.": "در حالت دمو متصل شد.",
    "Decoded successfully.": "رمزگشایی با موفقیت انجام شد.",
    "VIN length invalid. Must be 17 characters.": "طول VIN نامعتبر است. باید ۱۷ کاراکتر باشد.",
    "Loading local VIN (VPIC) database (SQLite) for the first and only time - please wait before using the VIN decoder.": "پایگاه داده محلی VIN برای اولین و آخرین بار در حال بارگذاری است؛ لطفاً قبل از استفاده از رمزگشای VIN صبر کنید.",
    "Successfully loaded local VIN (VPIC) database - you may now decode VINs as expected.": "پایگاه داده VIN بارگذاری شد؛ اکنون می‌توانید VIN را رمزگشایی کنید.",
    vinDbFailed: "بارگذاری پایگاه داده VIN ناموفق بود؛ ممکن است رمزگشایی کار نکند. برنامه را دوباره اجرا کنید.",
    connectedTo: "به پورت {1} با نرخ {2} باود متصل شد",
    connectFailed: "اتصال ناموفق بود. خطا: {1}",
    checkDigit: "رقم کنترل درست نیست. مورد انتظار «{1}»، یافت‌شده «{2}»",
    invalidChar: "کاراکتر نامعتبر «{1}» در موقعیت {2}. {3}",
    connLabel: "ELM327 از طریق {port} متصل است",
    connNone: "ELM327 متصل نیست",
    connDetails: "اتصال از طریق پورت سریال {port}",
    connDetailsNone: "اتصالی برقرار نیست",
    demoBar: "حالت دمو فعال · داده‌های شبیه‌سازی‌شده",
    resume: "ادامه",
  },
  zh: {
    notification: "通知",
    "TROUBLE CODES": "故障码",
    "Scanned for diagnostic trouble codes.": "已完成故障码扫描。",
    "Cleared all pending diagnostic trouble codes.": "已清除所有故障码。",
    "CONNECTED VIA ELM": "已通过 ELM 连接",
    "DISCONNECTED FROM ELM": "已与 ELM 断开",
    "PID INDEX": "PID 列表",
    "Updated list of supported parameter ID's.": "已更新支持的 PID 列表。",
    "READINESS TESTS": "就绪测试",
    "Updated I/M readiness test information.": "已更新 I/M 就绪状态信息。",
    "VIN DECODING": "VIN 解码",
    "VIN Decoder Database": "VIN 数据库",
    "Connection dropped": "连接已断开",
    "Connected in demo mode.": "已以演示模式连接。",
    "Decoded successfully.": "解码成功。",
    "VIN length invalid. Must be 17 characters.": "VIN 长度无效，必须为 17 位。",
    "Loading local VIN (VPIC) database (SQLite) for the first and only time - please wait before using the VIN decoder.": "正在首次加载本地 VIN 数据库（仅需一次），请稍候再使用 VIN 解码。",
    "Successfully loaded local VIN (VPIC) database - you may now decode VINs as expected.": "本地 VIN 数据库加载完成，现在可以解码 VIN。",
    vinDbFailed: "VIN 数据库加载失败，VIN 解码可能无法使用。请重启应用。",
    connectedTo: "已连接端口 {1}，波特率 {2}",
    connectFailed: "连接失败。错误：{1}",
    checkDigit: "校验位不正确。应为“{1}”，实际为“{2}”",
    invalidChar: "无效的 VIN 字符“{1}”，位置 {2}。{3}",
    connLabel: "ELM327 已通过 {port} 连接",
    connNone: "ELM327 未连接",
    connDetails: "已通过串口 {port} 连接",
    connDetailsNone: "未建立连接",
    demoBar: "演示模式 · 模拟数据",
    resume: "继续",
  },
  ru: {
    notification: "Уведомление",
    "TROUBLE CODES": "Коды ошибок",
    "Scanned for diagnostic trouble codes.": "Поиск кодов ошибок выполнен.",
    "Cleared all pending diagnostic trouble codes.": "Все коды ошибок сброшены.",
    "CONNECTED VIA ELM": "Подключено через ELM",
    "DISCONNECTED FROM ELM": "Отключено от ELM",
    "PID INDEX": "Список PID",
    "Updated list of supported parameter ID's.": "Список поддерживаемых PID обновлён.",
    "READINESS TESTS": "Тесты готовности",
    "Updated I/M readiness test information.": "Данные готовности I/M обновлены.",
    "VIN DECODING": "Расшифровка VIN",
    "VIN Decoder Database": "База данных VIN",
    "Connection dropped": "Соединение потеряно",
    "Connected in demo mode.": "Подключено в демо-режиме.",
    "Decoded successfully.": "Расшифровано успешно.",
    "VIN length invalid. Must be 17 characters.": "Неверная длина VIN. Должно быть 17 символов.",
    "Loading local VIN (VPIC) database (SQLite) for the first and only time - please wait before using the VIN decoder.": "Первичная загрузка локальной базы VIN (выполняется один раз) — подождите перед расшифровкой VIN.",
    "Successfully loaded local VIN (VPIC) database - you may now decode VINs as expected.": "Локальная база VIN загружена — можно расшифровывать VIN.",
    vinDbFailed: "Не удалось загрузить базу VIN — расшифровка может не работать. Перезапустите приложение.",
    connectedTo: "Подключено к порту {1}, {2} бод",
    connectFailed: "Не удалось подключиться. Ошибка: {1}",
    checkDigit: "Контрольная цифра не сходится. Ожидалось «{1}», получено «{2}»",
    invalidChar: "Недопустимый символ VIN «{1}» в позиции {2}. {3}",
    connLabel: "ELM327 подключён через {port}",
    connNone: "ELM327 не подключён",
    connDetails: "Подключено через порт {port}",
    connDetailsNone: "Соединение не установлено",
    demoBar: "Демо-режим · имитация данных",
    resume: "Продолжить",
  },
};
const MESSAGE_PATTERNS = [
  [/^Connected to port (.+) on (\d+) baud$/, "connectedTo"],
  [/^Failed to connect\. Error: (.*)$/s, "connectFailed"],
  [/^Check digit does not calculate properly\. Expected '(.+)', Found '(.+)'$/, "checkDigit"],
  [/^Invalid VIN character: '(.+)' at position '(.+)'\. (.*)$/, "invalidChar"],
  [/^Failed loading database for the first time/, "vinDbFailed"],
];
const EN_MESSAGES = {
  notification: "Notification", connLabel: "ELM327 connected via {port}", connNone: "ELM327 not connected",
  connDetails: "Connected through serial port {port}", connDetailsNone: "No connection established",
  demoBar: "Demo mode active · reading simulated data", resume: "Resume",
};

/** Translate a known English notification/status string; unknown text is returned unchanged. */
export function localizeMessage(text, lang = getExplainLanguage()) {
  if (text == null) return text;
  const str = String(text).trim();
  const dict = MESSAGES[lang];
  if (!dict) return EN_MESSAGES[str] ?? text;
  if (dict[str]) return dict[str];
  // Titles arrive uppercased from the frontend; match case-insensitively.
  const ci = Object.keys(dict).find((k) => k.toLowerCase() === str.toLowerCase());
  if (ci) return dict[ci];
  if (/^VIN De\w+ Database$/i.test(str)) return dict["VIN Decoder Database"];
  for (const [re, key] of MESSAGE_PATTERNS) {
    const m = str.match(re);
    if (m) return dict[key].replace(/\{(\d)\}/g, (_, i) => m[i] ?? "");
  }
  return text;
}

export function msg(key, vars = {}, lang = getExplainLanguage()) {
  const s = (MESSAGES[lang] && MESSAGES[lang][key]) || EN_MESSAGES[key] || key;
  return s.replace(/\{(\w+)\}/g, (_, k) => vars[k] ?? "");
}

export function sensorLabel(name, lang = getExplainLanguage()) {
  return translateSensor(name, lang);
}

/** Re-label everything that shows a sensor name or a status line. */
function relabelDynamic(lang) {
  document.querySelectorAll(".card[data-name] h3").forEach((h3) => {
    h3.textContent = translateSensor(h3.parentElement.dataset.name, lang);
  });
  document.querySelectorAll(".graph-dropdown-menu li[data-name]").forEach((li) => {
    li.textContent = translateSensor(li.dataset.name, lang).toUpperCase();
  });
  document.querySelectorAll("#pid-list .name[data-name]").forEach((el) => {
    el.textContent = `${el.dataset.prefix}  ${translateSensor(el.dataset.name, lang).toUpperCase()}`;
  });
  const demo = document.querySelector("#demo-status label");
  if (demo) demo.textContent = msg("demoBar", {}, lang);
  const pause = document.getElementById("obd-pause");
  if (pause && window.obdViewPaused) pause.textContent = msg("resume", {}, lang);
}

/** Connection pill + connection screen status, driven by window.connectionPort. */
export function renderConnectionLabels(lang = getExplainLanguage()) {
  const label = document.getElementById("connection-label");
  const details = document.getElementById("connection-details");
  const port = window.connectionPort;
  if (label) label.textContent = port ? msg("connLabel", { port }, lang) : msg("connNone", {}, lang);
  if (details) details.textContent = port ? msg("connDetails", { port }, lang) : msg("connDetailsNone", {}, lang);
}

const STRINGS = {
  en: {
    tipConnect: "Connect", tipVin: "VIN decoding", tipDashboard: "Live overview", tipDtc: "Trouble codes",
    tipReadiness: "I/M readiness", tipPids: "Parameters", tipGraphs: "Graphs", tipTerminal: "Terminal", tipSettings: "Settings",
    search: "Search", language: "Language",
    connectTitle: "Connection", protocol: "OBD-II protocol", serialPort: "Serial port", baudRate: "Baud rate",
    connect: "Connect", disconnect: "Disconnect", connectHint: "Choose a serial port, then click Connect.",
    dashTitle: "Live Overview", dashSub: "Real-time sensor data streamed from your vehicle", pause: "Pause", clear: "Clear",
    pidsTitle: "Parameters", pidsSub: "Browse supported PIDs or add your own to the live overview", addPid: "Add PID",
    readyTitle: "I/M Readiness", readySub: "Emission-monitor status for inspection & maintenance", refresh: "Refresh", export: "Export",
    graphsTitle: "Graphs", graphsSub: "Plot any parameter over time",
    vinTitle: "VIN Decoder", vinSub: "Enter a 17-character VIN to retrieve vehicle specifications", decode: "Decode", vinPh: "Enter VIN",
    termTitle: "Terminal", termSub: "Send raw AT / OBD commands to the ELM327 adapter",
    setTitle: "Preferences", setSub: "Logging, diagnostics, privacy and units",
    logging: "Logging", diagnostics: "Diagnostics", privacy: "Privacy", units: "Unit conversion",
    recordResp: "Record OBD responses", replayResp: "Replay saved responses", hideNotif: "Hide notifications",
    chooseFile: "Choose a file", logPath: "Log file path",
    saveDtcs: "Save trouble codes", autoCheck: "Auto-check for codes", freezeFrame: "Read from freeze frame", autoConnect: "Auto-connect on startup",
    partialVin: "Show partial VIN", delLogs: "Delete logs on exit",
    speed: "Speed", distance: "Distance", temperature: "Temperature", torque: "Torque", pressure: "Pressure", flowRate: "Flow rate",
  },
  es: {
    tipConnect: "Conexión", tipVin: "Decodificar VIN", tipDashboard: "Vista en vivo", tipDtc: "Códigos de falla",
    tipReadiness: "Preparación I/M", tipPids: "Parámetros", tipGraphs: "Gráficas", tipTerminal: "Terminal", tipSettings: "Ajustes",
    search: "Buscar", language: "Idioma",
    connectTitle: "Conexión", protocol: "Protocolo OBD-II", serialPort: "Puerto serie", baudRate: "Velocidad (baudios)",
    connect: "Conectar", disconnect: "Desconectar", connectHint: "Elige un puerto serie y pulsa Conectar.",
    dashTitle: "Vista en vivo", dashSub: "Datos de sensores en tiempo real desde tu vehículo", pause: "Pausar", clear: "Limpiar",
    pidsTitle: "Parámetros", pidsSub: "Explora los PID compatibles o añade los tuyos a la vista en vivo", addPid: "Añadir PID",
    readyTitle: "Preparación I/M", readySub: "Estado de los monitores de emisiones para inspección", refresh: "Actualizar", export: "Exportar",
    graphsTitle: "Gráficas", graphsSub: "Grafica cualquier parámetro en el tiempo",
    vinTitle: "Decodificador VIN", vinSub: "Introduce un VIN de 17 caracteres para obtener los datos del vehículo", decode: "Decodificar", vinPh: "Introduce el VIN",
    termTitle: "Terminal", termSub: "Envía comandos AT / OBD al adaptador ELM327",
    setTitle: "Preferencias", setSub: "Registro, diagnóstico, privacidad y unidades",
    logging: "Registro", diagnostics: "Diagnóstico", privacy: "Privacidad", units: "Unidades",
    recordResp: "Grabar respuestas OBD", replayResp: "Reproducir respuestas guardadas", hideNotif: "Ocultar notificaciones",
    chooseFile: "Elegir archivo", logPath: "Ruta del registro",
    saveDtcs: "Guardar códigos de falla", autoCheck: "Buscar códigos automáticamente", freezeFrame: "Leer cuadro congelado", autoConnect: "Conectar al iniciar",
    partialVin: "Mostrar VIN parcial", delLogs: "Borrar registros al salir",
    speed: "Velocidad", distance: "Distancia", temperature: "Temperatura", torque: "Par", pressure: "Presión", flowRate: "Caudal",
  },
  fa: {
    tipConnect: "اتصال", tipVin: "رمزگشایی VIN", tipDashboard: "نمای زنده", tipDtc: "کدهای خطا",
    tipReadiness: "آمادگی I/M", tipPids: "پارامترها", tipGraphs: "نمودارها", tipTerminal: "ترمینال", tipSettings: "تنظیمات",
    search: "جستجو", language: "زبان",
    connectTitle: "اتصال", protocol: "پروتکل OBD-II", serialPort: "پورت سریال", baudRate: "نرخ باود",
    connect: "اتصال", disconnect: "قطع اتصال", connectHint: "یک پورت سریال انتخاب کنید و روی اتصال بزنید.",
    dashTitle: "نمای زنده", dashSub: "داده‌های لحظه‌ای سنسورهای خودرو", pause: "توقف", clear: "پاک کردن",
    pidsTitle: "پارامترها", pidsSub: "PIDهای پشتیبانی‌شده را ببینید یا PID دلخواه اضافه کنید", addPid: "افزودن PID",
    readyTitle: "آمادگی I/M", readySub: "وضعیت مانیتورهای آلایندگی برای معاینه فنی", refresh: "به‌روزرسانی", export: "خروجی",
    graphsTitle: "نمودارها", graphsSub: "نمایش هر پارامتر در طول زمان",
    vinTitle: "رمزگشای VIN", vinSub: "شماره VIN هفده‌رقمی را وارد کنید تا مشخصات خودرو نمایش داده شود", decode: "رمزگشایی", vinPh: "VIN را وارد کنید",
    termTitle: "ترمینال", termSub: "ارسال دستورات AT / OBD به آداپتور ELM327",
    setTitle: "تنظیمات", setSub: "ثبت داده، عیب‌یابی، حریم خصوصی و واحدها",
    logging: "ثبت داده", diagnostics: "عیب‌یابی", privacy: "حریم خصوصی", units: "تبدیل واحد",
    recordResp: "ضبط پاسخ‌های OBD", replayResp: "پخش پاسخ‌های ذخیره‌شده", hideNotif: "پنهان کردن اعلان‌ها",
    chooseFile: "انتخاب فایل", logPath: "مسیر فایل گزارش",
    saveDtcs: "ذخیره کدهای خطا", autoCheck: "بررسی خودکار کدها", freezeFrame: "خواندن از فریز فریم", autoConnect: "اتصال خودکار هنگام شروع",
    partialVin: "نمایش بخشی از VIN", delLogs: "حذف گزارش‌ها هنگام خروج",
    speed: "سرعت", distance: "مسافت", temperature: "دما", torque: "گشتاور", pressure: "فشار", flowRate: "دبی",
  },
  zh: {
    tipConnect: "连接", tipVin: "VIN 解码", tipDashboard: "实时概览", tipDtc: "故障码",
    tipReadiness: "I/M 就绪状态", tipPids: "参数", tipGraphs: "图表", tipTerminal: "终端", tipSettings: "设置",
    search: "搜索", language: "语言",
    connectTitle: "连接", protocol: "OBD-II 协议", serialPort: "串口", baudRate: "波特率",
    connect: "连接", disconnect: "断开", connectHint: "选择串口，然后点击“连接”。",
    dashTitle: "实时概览", dashSub: "来自车辆的实时传感器数据", pause: "暂停", clear: "清除",
    pidsTitle: "参数", pidsSub: "浏览支持的 PID，或将自定义 PID 添加到实时概览", addPid: "添加 PID",
    readyTitle: "I/M 就绪状态", readySub: "用于年检的排放监测器状态", refresh: "刷新", export: "导出",
    graphsTitle: "图表", graphsSub: "按时间绘制任意参数",
    vinTitle: "VIN 解码器", vinSub: "输入 17 位 VIN 以获取车辆信息", decode: "解码", vinPh: "输入 VIN",
    termTitle: "终端", termSub: "向 ELM327 适配器发送 AT / OBD 指令",
    setTitle: "偏好设置", setSub: "日志、诊断、隐私与单位",
    logging: "日志", diagnostics: "诊断", privacy: "隐私", units: "单位换算",
    recordResp: "记录 OBD 响应", replayResp: "回放已保存的响应", hideNotif: "隐藏通知",
    chooseFile: "选择文件", logPath: "日志文件路径",
    saveDtcs: "保存故障码", autoCheck: "自动读取故障码", freezeFrame: "读取冻结帧", autoConnect: "启动时自动连接",
    partialVin: "部分显示 VIN", delLogs: "退出时删除日志",
    speed: "速度", distance: "距离", temperature: "温度", torque: "扭矩", pressure: "压力", flowRate: "流量",
  },
  ru: {
    tipConnect: "Подключение", tipVin: "Расшифровка VIN", tipDashboard: "Данные в реальном времени", tipDtc: "Коды ошибок",
    tipReadiness: "Готовность I/M", tipPids: "Параметры", tipGraphs: "Графики", tipTerminal: "Терминал", tipSettings: "Настройки",
    search: "Поиск", language: "Язык",
    connectTitle: "Подключение", protocol: "Протокол OBD-II", serialPort: "Последовательный порт", baudRate: "Скорость (бод)",
    connect: "Подключить", disconnect: "Отключить", connectHint: "Выберите порт и нажмите «Подключить».",
    dashTitle: "Данные в реальном времени", dashSub: "Показания датчиков вашего автомобиля", pause: "Пауза", clear: "Очистить",
    pidsTitle: "Параметры", pidsSub: "Поддерживаемые PID и добавление собственных", addPid: "Добавить PID",
    readyTitle: "Готовность I/M", readySub: "Статус мониторов экологических систем для техосмотра", refresh: "Обновить", export: "Экспорт",
    graphsTitle: "Графики", graphsSub: "Любой параметр на графике во времени",
    vinTitle: "Расшифровка VIN", vinSub: "Введите 17-значный VIN, чтобы узнать данные автомобиля", decode: "Расшифровать", vinPh: "Введите VIN",
    termTitle: "Терминал", termSub: "Отправка AT / OBD команд адаптеру ELM327",
    setTitle: "Настройки", setSub: "Журнал, диагностика, конфиденциальность и единицы",
    logging: "Журнал", diagnostics: "Диагностика", privacy: "Конфиденциальность", units: "Единицы измерения",
    recordResp: "Записывать ответы OBD", replayResp: "Воспроизводить сохранённые", hideNotif: "Скрыть уведомления",
    chooseFile: "Выбрать файл", logPath: "Путь к журналу",
    saveDtcs: "Сохранять коды ошибок", autoCheck: "Автопроверка кодов", freezeFrame: "Читать стоп-кадр", autoConnect: "Автоподключение при запуске",
    partialVin: "Показывать часть VIN", delLogs: "Удалять журналы при выходе",
    speed: "Скорость", distance: "Расстояние", temperature: "Температура", torque: "Крутящий момент", pressure: "Давление", flowRate: "Расход",
  },
};

// Tag existing markup so the HTML stays readable.
const TAGS = [
  ['[data-screen="connect-settings"]', "tip", "tipConnect"],
  ['[data-screen="vin"]', "tip", "tipVin"],
  ['[data-screen="dashboard"]', "tip", "tipDashboard"],
  ['[data-screen="view-dtcs"]', "tip", "tipDtc"],
  ['[data-screen="readiness-tests"]', "tip", "tipReadiness"],
  ['[data-screen="edit"]', "tip", "tipPids"],
  ['[data-screen="graphs"]', "tip", "tipGraphs"],
  ['[data-screen="terminal"]', "tip", "tipTerminal"],
  ['[data-screen="settings"]', "tip", "tipSettings"],
  [".search", "ph", "search"],
  [".vin-input", "ph", "vinPh"],
  ["#connect-header", "text", "connectTitle"],
  ["#protocol-dropdown > label", "text", "protocol"],
  ["#serial-port-dropdown .label-row label", "text", "serialPort"],
  ["#baud-rate-dropdown > label", "text", "baudRate"],
  ["#btn-connect", "text", "connect"],
  ["#btn-disconnect", "text", "disconnect"],
  ["#dashboard-header", "text", "dashTitle"],
  ["#dashboard .connection-details", "text", "dashSub"],
  ["#obd-clear", "text", "clear"],
  ["#pid-add", "text", "addPid"],
  ["#readiness-tests-header", "text", "readyTitle"],
  ["#readiness-test-refresh", "text", "refresh"],
  ["#readiness-test-export", "text", "export"],
  ["#graphs-header", "text", "graphsTitle"],
  ["#graphs .connection-details", "text", "graphsSub"],
  ["#vin-decoding-header", "text", "vinTitle"],
  ["#vin .connection-details", "text", "vinSub"],
  ["#vin-decode-start", "text", "decode"],
  ["#vin-export", "text", "export"],
  ["#terminal .screen-label", "text", "termTitle"],
  ["#terminal .connection-details", "text", "termSub"],
  ["#settings-header", "text", "setTitle"],
  ["#settings .connection-details", "text", "setSub"],
  ["#log-file-button", "text", "chooseFile"],
];

const SWITCH_LABELS = {
  "record-responses": "recordResp", "replay-responses": "replayResp", "hide-notifications": "hideNotif",
  "save-dtcs": "saveDtcs", "auto-check-codes": "autoCheck", "use-freeze-frame": "freezeFrame",
  "auto-connect": "autoConnect", "hide-vin": "partialVin", "del-logs": "delLogs",
};
const UNIT_LABELS = { speed: "speed", distance: "distance", temperature: "temperature", torque: "torque", pressure: "pressure", flowRate: "flowRate" };

function tagMarkup() {
  for (const [sel, kind, key] of TAGS) {
    document.querySelectorAll(sel).forEach((el) => {
      el.dataset[kind === "tip" ? "i18nTip" : kind === "ph" ? "i18nPh" : "i18n"] = key;
    });
  }
  for (const [id, key] of Object.entries(SWITCH_LABELS)) {
    const label = document.getElementById(id)?.parentElement?.querySelector(".settings-label");
    if (label) label.dataset.i18n = key;
  }
  for (const [target, key] of Object.entries(UNIT_LABELS)) {
    const label = document.querySelector(`[data-target="${target}"]`)?.previousElementSibling;
    if (label) label.dataset.i18n = key;
  }
  const sections = { LOGGING: "logging", DIAGNOSTICS: "diagnostics", PRIVACY: "privacy", "UNIT CONVERSION": "units" };
  document.querySelectorAll("#settings .screen-label").forEach((el) => {
    const key = sections[el.textContent.trim()];
    if (key) el.dataset.i18n = key;
  });
  const logPath = [...document.querySelectorAll("#settings .settings-label")].find((e) => e.textContent.trim() === "LOG FILE PATH");
  if (logPath) logPath.dataset.i18n = "logPath";

}

export function t(key, lang = getExplainLanguage()) {
  return (STRINGS[lang] && STRINGS[lang][key]) || STRINGS.en[key] || key;
}

function applyLanguage(lang) {
  document.documentElement.lang = lang;
  const dir = LOCALES[lang].meta.dir;
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n, lang);
    // Mirror text direction for right-to-left languages without flipping the layout.
    el.style.direction = dir;
    el.style.unicodeBidi = "plaintext";
  });
  document.querySelectorAll("[data-i18n-tip]").forEach((el) => (el.dataset.tooltip = t(el.dataset.i18nTip, lang)));
  document.querySelectorAll("[data-i18n-ph]").forEach((el) => (el.placeholder = t(el.dataset.i18nPh, lang)));
  const pause = document.getElementById("obd-pause");
  if (pause && !window.obdViewPaused) pause.textContent = t("pause", lang);

  relabelDynamic(lang);
  relabelDashboard(lang);
  refreshDashboardNote();

  menuButton.querySelector(".lang-current").textContent = LOCALES[lang].meta.native;
  menu.querySelectorAll("li").forEach((li) => li.classList.toggle("active", li.dataset.lang === lang));
  menuButton.setAttribute("title", t("language", lang));
}

// ---------- Header picker ----------

const menuWrap = document.createElement("div");
menuWrap.className = "lang-menu";
menuWrap.innerHTML = `
  <button class="lang-button" type="button" aria-haspopup="listbox">
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>
    <span class="lang-current"></span>
    <svg class="chev" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>
  </button>
  <ul class="lang-list" role="listbox">
    ${LANGUAGE_ORDER.map((l) => `<li role="option" data-lang="${l}"><span>${LOCALES[l].meta.native}</span><small>${LOCALES[l].meta.name}</small></li>`).join("")}
  </ul>`;
const menuButton = menuWrap.querySelector(".lang-button");
const menu = menuWrap.querySelector(".lang-list");

menuButton.addEventListener("click", (e) => {
  e.stopPropagation();
  menuWrap.classList.toggle("open");
});
document.addEventListener("click", () => menuWrap.classList.remove("open"));
menu.addEventListener("click", (e) => {
  const li = e.target.closest("li");
  if (!li) return;
  setExplainLanguage(li.dataset.lang);
  menuWrap.classList.remove("open");
});

document.querySelector(".header")?.appendChild(menuWrap);
window.addEventListener("obdium-language", (e) => applyLanguage(e.detail));

tagMarkup();
applyLanguage(getExplainLanguage());

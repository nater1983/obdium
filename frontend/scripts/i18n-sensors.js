// Localized names for the live sensor values the backend streams.
// The backend always sends English names; they stay the internal key
// (cards, graphs and search match on them) and only the label is translated.

// [en, es, fa, zh, ru]
const BASE = {
  "Absolute Barometric Pressure": ["Presión barométrica absoluta", "فشار بارومتریک مطلق", "绝对大气压力", "Абсолютное атмосферное давление"],
  "Abs. Throttle Pos.": ["Posición absoluta del acelerador", "موقعیت مطلق دریچه گاز", "节气门绝对位置", "Абс. положение дросселя"],
  "Accelerator Pedal Pos.": ["Posición del pedal del acelerador", "موقعیت پدال گاز", "加速踏板位置", "Положение педали газа"],
  "Actual Engine Torque": ["Par motor real", "گشتاور واقعی موتور", "实际发动机扭矩", "Фактический крутящий момент"],
  "Ambient Air Temp.": ["Temp. del aire ambiente", "دمای هوای محیط", "环境空气温度", "Темп. окружающего воздуха"],
  "Boost Gauge Pressure": ["Presión de sobrealimentación", "فشار بوست", "增压压力", "Давление наддува"],
  "Catalyst Temp.": ["Temp. del catalizador", "دمای کاتالیست", "三元催化器温度", "Темп. катализатора"],
  "Commanded EGR": ["EGR comandado", "EGR فرمان‌داده‌شده", "EGR 指令值", "Заданное EGR"],
  "Commanded EVAP Purge": ["Purga EVAP comandada", "پاک‌سازی EVAP فرمان‌داده‌شده", "EVAP 净化指令值", "Заданная продувка EVAP"],
  "Control Module Voltage": ["Voltaje del módulo de control", "ولتاژ ماژول کنترل", "控制模块电压", "Напряжение блока управления"],
  "Coolant Temp.": ["Temp. del refrigerante", "دمای مایع خنک‌کننده", "冷却液温度", "Темп. охлаждающей жидкости"],
  "Cylinder Fuel Rate": ["Caudal de combustible por cilindro", "نرخ سوخت سیلندر", "单缸燃油量", "Расход топлива на цилиндр"],
  "Dist. Since Codes Cleared": ["Distancia desde borrado de códigos", "مسافت از پاک شدن کدها", "清码后行驶里程", "Пробег после сброса кодов"],
  "Dist. With Check Engine Light": ["Distancia con testigo de motor", "مسافت با چراغ چک روشن", "故障灯亮起后行驶里程", "Пробег с горящим Check Engine"],
  "Drivers Demand Engine Torque": ["Par solicitado por el conductor", "گشتاور درخواستی راننده", "驾驶员需求扭矩", "Запрошенный водителем момент"],
  "EGR Error": ["Error de EGR", "خطای EGR", "EGR 误差", "Ошибка EGR"],
  "Engine Fuel Rate": ["Consumo de combustible", "نرخ مصرف سوخت موتور", "发动机燃油消耗率", "Расход топлива двигателем"],
  "Engine Load": ["Carga del motor", "بار موتور", "发动机负荷", "Нагрузка двигателя"],
  "Engine Oil Life": ["Vida útil del aceite", "عمر روغن موتور", "机油寿命", "Ресурс моторного масла"],
  "Engine Oil Pressure": ["Presión del aceite", "فشار روغن موتور", "机油压力", "Давление масла"],
  "Engine Oil Temp.": ["Temp. del aceite", "دمای روغن موتور", "机油温度", "Темп. масла"],
  "Engine Runtime": ["Tiempo de funcionamiento", "زمان کارکرد موتور", "发动机运行时间", "Время работы двигателя"],
  "Engine Speed": ["Régimen del motor", "دور موتور", "发动机转速", "Обороты двигателя"],
  "Ethanol Fuel Percentage": ["Porcentaje de etanol", "درصد اتانول سوخت", "乙醇燃料比例", "Доля этанола в топливе"],
  "EVAP System Vapor Pressure": ["Presión de vapor EVAP", "فشار بخار سیستم EVAP", "EVAP 系统蒸气压力", "Давление паров EVAP"],
  "Fuel Injection Timing": ["Avance de inyección", "زمان‌بندی پاشش سوخت", "喷油正时", "Угол впрыска топлива"],
  "Fuel Pressure": ["Presión de combustible", "فشار سوخت", "燃油压力", "Давление топлива"],
  "Fuel Rail Gauge Pressure": ["Presión manométrica del riel", "فشار نسبی ریل سوخت", "油轨表压", "Избыточное давление в рампе"],
  "Fuel Rail Pressure": ["Presión del riel de combustible", "فشار ریل سوخت", "油轨压力", "Давление в топливной рампе"],
  "Idle Engine Torque": ["Par motor en ralentí", "گشتاور موتور در دور آرام", "怠速扭矩", "Момент на холостом ходу"],
  "Intake Air Temp.": ["Temp. del aire de admisión", "دمای هوای ورودی", "进气温度", "Темп. впускного воздуха"],
  "Intake Manifold Abs. Pressure": ["Presión absoluta del colector", "فشار مطلق منیفولد ورودی", "进气歧管绝对压力", "Абс. давление во впуске"],
  "Long Term Fuel Trim": ["Ajuste de combustible a largo plazo", "اصلاح سوخت بلندمدت", "长期燃油修正", "Долгосрочная коррекция топлива"],
  "MAF Airflow Rate": ["Flujo de aire MAF", "دبی هوای MAF", "MAF 进气流量", "Расход воздуха (MAF)"],
  "MAF Maximum Airflow Rate": ["Flujo máximo de aire MAF", "حداکثر دبی هوای MAF", "MAF 最大进气流量", "Макс. расход воздуха (MAF)"],
  "Maximum AFR Value": ["Valor máximo de AFR", "حداکثر مقدار AFR", "最大空燃比", "Макс. значение AFR"],
  "Maximum Intake Abs. Pressure": ["Presión máxima de admisión", "حداکثر فشار مطلق ورودی", "最大进气绝对压力", "Макс. абс. давление во впуске"],
  "Maximum O2 Sensor Current": ["Corriente máxima del sensor O2", "حداکثر جریان سنسور اکسیژن", "氧传感器最大电流", "Макс. ток датчика O2"],
  "Maximum O2 Sensor Voltage": ["Voltaje máximo del sensor O2", "حداکثر ولتاژ سنسور اکسیژن", "氧传感器最大电压", "Макс. напряжение датчика O2"],
  "Odometer": ["Odómetro", "کیلومترشمار", "总里程", "Одометр"],
  "Reference Engine Torque": ["Par motor de referencia", "گشتاور مرجع موتور", "参考扭矩", "Эталонный крутящий момент"],
  "Relative Throttle Pos.": ["Posición relativa del acelerador", "موقعیت نسبی دریچه گاز", "节气门相对位置", "Отн. положение дросселя"],
  "Short Term Fuel Trim": ["Ajuste de combustible a corto plazo", "اصلاح سوخت کوتاه‌مدت", "短期燃油修正", "Краткосрочная коррекция топлива"],
  "Throttle Pos.": ["Posición del acelerador", "موقعیت دریچه گاز", "节气门位置", "Положение дросселя"],
  "Time Since Codes Cleared": ["Tiempo desde borrado de códigos", "زمان از پاک شدن کدها", "清码后时间", "Время после сброса кодов"],
  "Time With Check Engine Light": ["Tiempo con testigo de motor", "زمان با چراغ چک روشن", "故障灯亮起时间", "Время с горящим Check Engine"],
  "Timing Advance": ["Avance de encendido", "آوانس جرقه", "点火提前角", "Угол опережения зажигания"],
  "Turbocharger RPM": ["RPM del turbo", "دور توربو", "涡轮转速", "Обороты турбины"],
  "Vehicle Speed": ["Velocidad del vehículo", "سرعت خودرو", "车速", "Скорость автомобиля"],
  "Warm-Ups Since Codes Cleared": ["Calentamientos desde borrado", "دفعات گرم شدن از پاک شدن کدها", "清码后暖机次数", "Прогревов после сброса кодов"],
};

// Words used inside parenthetical qualifiers and patterns.
const WORDS = {
  bank: ["Banco", "بانک", "排", "Ряд"],
  sensor: ["Sensor", "سنسور", "传感器", "Датчик"],
  sensors: ["Sensores", "سنسورها", "传感器", "Датчики"],
  mode: ["Modo", "حالت", "模式", "Режим"],
  session: ["Sesión", "جلسه", "本次", "Сеанс"],
  o2: ["Sensor O2", "سنسور اکسیژن", "氧传感器", "Датчик O2"],
  voltage: ["Voltaje", "ولتاژ", "电压", "Напряжение"],
  enginePoint: ["Par motor punto {n}", "گشتاور موتور نقطه {n}", "发动机第 {n} 点扭矩", "Момент двигателя, точка {n}"],
};

const LANG_INDEX = { es: 0, fa: 1, zh: 2, ru: 3 };

function word(key, i) {
  return WORDS[key][i];
}

function translateQualifier(q, i) {
  // "(Bank 1: Sensor 2)", "(Sensors: A)", "(Mode 01)", "(Session)", "(Bank 1)", "(C)"
  return q
    .replace(/\bBank\b/g, word("bank", i))
    .replace(/\bSensors\b/g, word("sensors", i))
    .replace(/\bSensor\b/g, word("sensor", i))
    .replace(/\bMode\b/g, word("mode", i))
    .replace(/\bSession\b/g, word("session", i));
}

export function translateSensor(name, lang) {
  const i = LANG_INDEX[lang];
  if (i === undefined || !name) return name;
  const n = String(name).trim();

  // "O2 Sensor (3) AFR" / "O2 Sensor (3) STFT" / "O2 Sensor (3) Voltage (2)"
  let m = n.match(/^O2 Sensor \((\d+)\) (AFR|STFT|Voltage)(?: \((\d+)\))?$/i);
  if (m) {
    const what = m[2].toLowerCase() === "voltage" ? word("voltage", i) : m[2].toUpperCase();
    return `${word("o2", i)} ${m[1]} · ${what}${m[3] ? ` ${m[3]}` : ""}`;
  }

  m = n.match(/^Engine Point (\d+) Torque$/i);
  if (m) return word("enginePoint", i).replace("{n}", m[1]);

  m = n.match(/^(.*?)\s*(\([^)]*\))?$/);
  const base = m[1];
  const qualifier = m[2] || "";
  const key = Object.keys(BASE).find((k) => k.toLowerCase() === base.toLowerCase());
  if (!key) return name; // custom PID or unknown — keep as typed
  return `${BASE[key][i]}${qualifier ? " " + translateQualifier(qualifier, i) : ""}`;
}

//! 世界时钟的城市表：名称、国家/地区、检索词、纬度、经度、Windows 时区标识。
pub struct City {
    pub name: &'static str,
    pub country: &'static str,
    /// 英文名，同时作为存盘与接口用的标识
    pub key: &'static str,
    pub lat: f32,
    pub lon: f32,
    /// 多个候选用 | 分隔：Windows 近年拆出的新时区在前，旧系统没有时用后面的
    pub tz: &'static str,
}
macro_rules! cities { ($($n:literal $c:literal $k:literal $la:literal $lo:literal $t:literal;)*) => {
    pub static CITIES: &[City] = &[$(City{name:$n,country:$c,key:$k,lat:$la,lon:$lo,tz:$t}),*];
}}
cities! {
"北京" "中国" "Beijing" 39.9 116.4 "China Standard Time";
"上海" "中国" "Shanghai" 31.2 121.5 "China Standard Time";
"广州" "中国" "Guangzhou" 23.1 113.3 "China Standard Time";
"深圳" "中国" "Shenzhen" 22.5 114.1 "China Standard Time";
"成都" "中国" "Chengdu" 30.7 104.1 "China Standard Time";
"重庆" "中国" "Chongqing" 29.6 106.5 "China Standard Time";
"武汉" "中国" "Wuhan" 30.6 114.3 "China Standard Time";
"西安" "中国" "Xi'an" 34.3 108.9 "China Standard Time";
"杭州" "中国" "Hangzhou" 30.3 120.2 "China Standard Time";
"香港" "中国" "Hong Kong" 22.3 114.2 "China Standard Time";
"澳门" "中国" "Macau" 22.2 113.5 "China Standard Time";
"台北" "台湾" "Taipei" 25.0 121.5 "Taipei Standard Time";
"东京" "日本" "Tokyo" 35.7 139.7 "Tokyo Standard Time";
"大阪" "日本" "Osaka" 34.7 135.5 "Tokyo Standard Time";
"京都" "日本" "Kyoto" 35.0 135.8 "Tokyo Standard Time";
"名古屋" "日本" "Nagoya" 35.2 136.9 "Tokyo Standard Time";
"札幌" "日本" "Sapporo" 43.1 141.4 "Tokyo Standard Time";
"福冈" "日本" "Fukuoka" 33.6 130.4 "Tokyo Standard Time";
"首尔" "韩国" "Seoul" 37.6 127.0 "Korea Standard Time";
"釜山" "韩国" "Busan" 35.2 129.1 "Korea Standard Time";
"平壤" "朝鲜" "Pyongyang" 39.0 125.8 "North Korea Standard Time";
"乌兰巴托" "蒙古" "Ulaanbaatar" 47.9 106.9 "Ulaanbaatar Standard Time";
"新加坡" "新加坡" "Singapore" 1.4 103.8 "Singapore Standard Time";
"吉隆坡" "马来西亚" "Kuala Lumpur" 3.1 101.7 "Singapore Standard Time";
"马尼拉" "菲律宾" "Manila" 14.6 121.0 "Singapore Standard Time";
"雅加达" "印度尼西亚" "Jakarta" -6.2 106.8 "SE Asia Standard Time";
"巴厘岛" "印度尼西亚" "Bali" -8.7 115.2 "Singapore Standard Time";
"曼谷" "泰国" "Bangkok" 13.8 100.5 "SE Asia Standard Time";
"河内" "越南" "Hanoi" 21.0 105.8 "SE Asia Standard Time";
"胡志明市" "越南" "Ho Chi Minh City" 10.8 106.7 "SE Asia Standard Time";
"金边" "柬埔寨" "Phnom Penh" 11.6 104.9 "SE Asia Standard Time";
"仰光" "缅甸" "Yangon" 16.8 96.2 "Myanmar Standard Time";
"达卡" "孟加拉国" "Dhaka" 23.8 90.4 "Bangladesh Standard Time";
"加德满都" "尼泊尔" "Kathmandu" 27.7 85.3 "Nepal Standard Time";
"新德里" "印度" "New Delhi" 28.6 77.2 "India Standard Time";
"孟买" "印度" "Mumbai" 19.1 72.9 "India Standard Time";
"班加罗尔" "印度" "Bengaluru" 13.0 77.6 "India Standard Time";
"科伦坡" "斯里兰卡" "Colombo" 6.9 79.9 "Sri Lanka Standard Time";
"卡拉奇" "巴基斯坦" "Karachi" 24.9 67.0 "Pakistan Standard Time";
"伊斯兰堡" "巴基斯坦" "Islamabad" 33.7 73.1 "Pakistan Standard Time";
"塔什干" "乌兹别克斯坦" "Tashkent" 41.3 69.2 "West Asia Standard Time";
"阿拉木图" "哈萨克斯坦" "Almaty" 43.2 76.9 "Qyzylorda Standard Time";
"喀布尔" "阿富汗" "Kabul" 34.5 69.2 "Afghanistan Standard Time";
"德黑兰" "伊朗" "Tehran" 35.7 51.4 "Iran Standard Time";
"迪拜" "阿联酋" "Dubai" 25.2 55.3 "Arabian Standard Time";
"阿布扎比" "阿联酋" "Abu Dhabi" 24.5 54.4 "Arabian Standard Time";
"多哈" "卡塔尔" "Doha" 25.3 51.5 "Arab Standard Time";
"利雅得" "沙特阿拉伯" "Riyadh" 24.7 46.7 "Arab Standard Time";
"科威特城" "科威特" "Kuwait City" 29.4 48.0 "Arab Standard Time";
"巴格达" "伊拉克" "Baghdad" 33.3 44.4 "Arabic Standard Time";
"巴库" "阿塞拜疆" "Baku" 40.4 49.9 "Azerbaijan Standard Time";
"第比利斯" "格鲁吉亚" "Tbilisi" 41.7 44.8 "Georgian Standard Time";
"埃里温" "亚美尼亚" "Yerevan" 40.2 44.5 "Caucasus Standard Time";
"耶路撒冷" "以色列" "Jerusalem" 31.8 35.2 "Israel Standard Time";
"安曼" "约旦" "Amman" 31.9 35.9 "Jordan Standard Time";
"贝鲁特" "黎巴嫩" "Beirut" 33.9 35.5 "Middle East Standard Time";
"伊斯坦布尔" "土耳其" "Istanbul" 41.0 29.0 "Turkey Standard Time";
"莫斯科" "俄罗斯" "Moscow" 55.8 37.6 "Russian Standard Time";
"圣彼得堡" "俄罗斯" "Saint Petersburg" 59.9 30.3 "Russian Standard Time";
"叶卡捷琳堡" "俄罗斯" "Yekaterinburg" 56.8 60.6 "Ekaterinburg Standard Time";
"新西伯利亚" "俄罗斯" "Novosibirsk" 55.0 82.9 "N. Central Asia Standard Time";
"海参崴" "俄罗斯" "Vladivostok" 43.1 131.9 "Vladivostok Standard Time";
"明斯克" "白俄罗斯" "Minsk" 53.9 27.6 "Belarus Standard Time";
"基辅" "乌克兰" "Kyiv" 50.5 30.5 "FLE Standard Time";
"赫尔辛基" "芬兰" "Helsinki" 60.2 24.9 "FLE Standard Time";
"塔林" "爱沙尼亚" "Tallinn" 59.4 24.8 "FLE Standard Time";
"里加" "拉脱维亚" "Riga" 56.9 24.1 "FLE Standard Time";
"维尔纽斯" "立陶宛" "Vilnius" 54.7 25.3 "FLE Standard Time";
"雅典" "希腊" "Athens" 38.0 23.7 "GTB Standard Time";
"布加勒斯特" "罗马尼亚" "Bucharest" 44.4 26.1 "GTB Standard Time";
"索非亚" "保加利亚" "Sofia" 42.7 23.3 "FLE Standard Time";
"华沙" "波兰" "Warsaw" 52.2 21.0 "Central European Standard Time";
"布拉格" "捷克" "Prague" 50.1 14.4 "Central Europe Standard Time";
"布达佩斯" "匈牙利" "Budapest" 47.5 19.0 "Central Europe Standard Time";
"贝尔格莱德" "塞尔维亚" "Belgrade" 44.8 20.5 "Central Europe Standard Time";
"维也纳" "奥地利" "Vienna" 48.2 16.4 "W. Europe Standard Time";
"柏林" "德国" "Berlin" 52.5 13.4 "W. Europe Standard Time";
"慕尼黑" "德国" "Munich" 48.1 11.6 "W. Europe Standard Time";
"法兰克福" "德国" "Frankfurt" 50.1 8.7 "W. Europe Standard Time";
"苏黎世" "瑞士" "Zurich" 47.4 8.5 "W. Europe Standard Time";
"日内瓦" "瑞士" "Geneva" 46.2 6.1 "W. Europe Standard Time";
"罗马" "意大利" "Rome" 41.9 12.5 "W. Europe Standard Time";
"米兰" "意大利" "Milan" 45.5 9.2 "W. Europe Standard Time";
"阿姆斯特丹" "荷兰" "Amsterdam" 52.4 4.9 "W. Europe Standard Time";
"斯德哥尔摩" "瑞典" "Stockholm" 59.3 18.1 "W. Europe Standard Time";
"奥斯陆" "挪威" "Oslo" 59.9 10.8 "W. Europe Standard Time";
"哥本哈根" "丹麦" "Copenhagen" 55.7 12.6 "Romance Standard Time";
"布鲁塞尔" "比利时" "Brussels" 50.9 4.4 "Romance Standard Time";
"巴黎" "法国" "Paris" 48.9 2.4 "Romance Standard Time";
"马德里" "西班牙" "Madrid" 40.4 -3.7 "Romance Standard Time";
"巴塞罗那" "西班牙" "Barcelona" 41.4 2.2 "Romance Standard Time";
"里斯本" "葡萄牙" "Lisbon" 38.7 -9.1 "GMT Standard Time";
"伦敦" "英国" "London" 51.5 -0.1 "GMT Standard Time";
"爱丁堡" "英国" "Edinburgh" 55.9 -3.2 "GMT Standard Time";
"都柏林" "爱尔兰" "Dublin" 53.3 -6.3 "GMT Standard Time";
"雷克雅未克" "冰岛" "Reykjavik" 64.1 -21.9 "Greenwich Standard Time";
"开罗" "埃及" "Cairo" 30.0 31.2 "Egypt Standard Time";
"卡萨布兰卡" "摩洛哥" "Casablanca" 33.6 -7.6 "Morocco Standard Time";
"阿尔及尔" "阿尔及利亚" "Algiers" 36.8 3.1 "W. Central Africa Standard Time";
"突尼斯" "突尼斯" "Tunis" 36.8 10.2 "W. Central Africa Standard Time";
"拉各斯" "尼日利亚" "Lagos" 6.5 3.4 "W. Central Africa Standard Time";
"阿克拉" "加纳" "Accra" 5.6 -0.2 "Greenwich Standard Time";
"内罗毕" "肯尼亚" "Nairobi" -1.3 36.8 "E. Africa Standard Time";
"亚的斯亚贝巴" "埃塞俄比亚" "Addis Ababa" 9.0 38.7 "E. Africa Standard Time";
"约翰内斯堡" "南非" "Johannesburg" -26.2 28.0 "South Africa Standard Time";
"开普敦" "南非" "Cape Town" -33.9 18.4 "South Africa Standard Time";
"路易港" "毛里求斯" "Port Louis" -20.2 57.5 "Mauritius Standard Time";
"珀斯" "澳大利亚" "Perth" -32.0 115.9 "W. Australia Standard Time";
"达尔文" "澳大利亚" "Darwin" -12.5 130.8 "AUS Central Standard Time";
"阿德莱德" "澳大利亚" "Adelaide" -34.9 138.6 "Cen. Australia Standard Time";
"布里斯班" "澳大利亚" "Brisbane" -27.5 153.0 "E. Australia Standard Time";
"悉尼" "澳大利亚" "Sydney" -33.9 151.2 "AUS Eastern Standard Time";
"墨尔本" "澳大利亚" "Melbourne" -37.8 145.0 "AUS Eastern Standard Time";
"堪培拉" "澳大利亚" "Canberra" -35.3 149.1 "AUS Eastern Standard Time";
"奥克兰" "新西兰" "Auckland" -36.8 174.8 "New Zealand Standard Time";
"惠灵顿" "新西兰" "Wellington" -41.3 174.8 "New Zealand Standard Time";
"苏瓦" "斐济" "Suva" -18.1 178.4 "Fiji Standard Time";
"关岛" "美国" "Guam" 13.5 144.8 "West Pacific Standard Time";
"檀香山" "美国" "Honolulu" 21.3 -157.9 "Hawaiian Standard Time";
"安克雷奇" "美国" "Anchorage" 61.2 -149.9 "Alaskan Standard Time";
"西雅图" "美国" "Seattle" 47.6 -122.3 "Pacific Standard Time";
"旧金山" "美国" "San Francisco" 37.8 -122.4 "Pacific Standard Time";
"洛杉矶" "美国" "Los Angeles" 34.1 -118.2 "Pacific Standard Time";
"圣迭戈" "美国" "San Diego" 32.7 -117.2 "Pacific Standard Time";
"拉斯维加斯" "美国" "Las Vegas" 36.2 -115.1 "Pacific Standard Time";
"凤凰城" "美国" "Phoenix" 33.4 -112.1 "US Mountain Standard Time";
"丹佛" "美国" "Denver" 39.7 -105.0 "Mountain Standard Time";
"芝加哥" "美国" "Chicago" 41.9 -87.6 "Central Standard Time";
"休斯敦" "美国" "Houston" 29.8 -95.4 "Central Standard Time";
"达拉斯" "美国" "Dallas" 32.8 -96.8 "Central Standard Time";
"纽约" "美国" "New York" 40.7 -74.0 "Eastern Standard Time";
"华盛顿" "美国" "Washington" 38.9 -77.0 "Eastern Standard Time";
"波士顿" "美国" "Boston" 42.4 -71.1 "Eastern Standard Time";
"费城" "美国" "Philadelphia" 40.0 -75.2 "Eastern Standard Time";
"亚特兰大" "美国" "Atlanta" 33.7 -84.4 "Eastern Standard Time";
"迈阿密" "美国" "Miami" 25.8 -80.2 "Eastern Standard Time";
"底特律" "美国" "Detroit" 42.3 -83.0 "Eastern Standard Time";
"温哥华" "加拿大" "Vancouver" 49.3 -123.1 "British Columbia Standard Time|Pacific Standard Time";
"卡尔加里" "加拿大" "Calgary" 51.0 -114.1 "Alberta Standard Time|Mountain Standard Time";
"温尼伯" "加拿大" "Winnipeg" 49.9 -97.1 "Manitoba Standard Time|Central Standard Time";
"多伦多" "加拿大" "Toronto" 43.7 -79.4 "Eastern Standard Time";
"蒙特利尔" "加拿大" "Montreal" 45.5 -73.6 "Eastern Standard Time";
"渥太华" "加拿大" "Ottawa" 45.4 -75.7 "Eastern Standard Time";
"哈利法克斯" "加拿大" "Halifax" 44.6 -63.6 "Atlantic Standard Time";
"圣约翰斯" "加拿大" "St. John's" 47.6 -52.7 "Newfoundland Standard Time";
"墨西哥城" "墨西哥" "Mexico City" 19.4 -99.1 "Central Standard Time (Mexico)";
"哈瓦那" "古巴" "Havana" 23.1 -82.4 "Cuba Standard Time";
"巴拿马城" "巴拿马" "Panama City" 9.0 -79.5 "SA Pacific Standard Time";
"波哥大" "哥伦比亚" "Bogota" 4.7 -74.1 "SA Pacific Standard Time";
"利马" "秘鲁" "Lima" -12.0 -77.0 "SA Pacific Standard Time";
"加拉加斯" "委内瑞拉" "Caracas" 10.5 -66.9 "Venezuela Standard Time";
"圣地亚哥" "智利" "Santiago" -33.4 -70.7 "Pacific SA Standard Time";
"布宜诺斯艾利斯" "阿根廷" "Buenos Aires" -34.6 -58.4 "Argentina Standard Time";
"蒙得维的亚" "乌拉圭" "Montevideo" -34.9 -56.2 "Montevideo Standard Time";
"里约热内卢" "巴西" "Rio de Janeiro" -22.9 -43.2 "E. South America Standard Time";
"圣保罗" "巴西" "Sao Paulo" -23.6 -46.6 "E. South America Standard Time";
"协调世界时" "UTC" "UTC" 0.0 0.0 "UTC";
}

/// 用标识或中文名精确查找。
pub fn find(key: &str) -> Option<&'static City> {
    CITIES.iter().find(|c| c.key.eq_ignore_ascii_case(key) || c.name == key)
}

/// 按中文名、国家、英文名模糊检索。
pub fn search(q: &str) -> Vec<&'static City> {
    let q = q.trim().to_lowercase();
    let mut v: Vec<_> = CITIES
        .iter()
        .filter(|c| c.name.contains(&q) || c.country.contains(&q) || c.key.to_lowercase().contains(&q))
        .collect();
    v.sort_by_key(|c| !(c.name.starts_with(&q) || c.key.to_lowercase().starts_with(&q)));
    v
}
/// 本机时区的代表城市，用来估计本地的日出日落。
pub fn local_city() -> Option<&'static City> {
    let id = super::time::local_tz_id();
    CITIES.iter().find(|c| c.tz.split('|').any(|t| t == id))
}

// SPEXT 新用户的语言默认值：面向中英混说。
//
// 上游在引导第一屏按系统语言猜「你说哪些语言」（总会带上英语），识别语言保持「自动」。
// SPEXT 的做法：
// - 猜出来的语言里没有中文时补上普通话（放最前面），用户仍可在第一屏去掉。
// - 说的语言只有普通话和英语时，识别语言设为中文（等同评测里的 `-l zh`，中英混说效果
//   比自动检测好，英文词照样能出）；说其他语言时回到上游的「自动」。
// 后端在全新安装时已经把识别语言默认成中文（src-tauri/src/spext/defaults.rs），
// 这里保证用户在引导里改了语言后两者一致。
import { speaksMandarin } from "./models";

const isChinese = (code: string) => code === "zh" || code === "yue";

/** 引导第一屏默认勾选的语言。 */
export const spextSuggestedLanguages = (guessed: string[]): string[] =>
  guessed.some(isChinese) ? guessed : ["zh", ...guessed];

/** 引导里选定语言后的识别语言设置（`selected_language`）。 */
export const spextLanguageIntent = (languages: string[]): string =>
  speaksMandarin(languages) && languages.every((l) => l === "zh" || l === "en")
    ? "zh"
    : "auto";

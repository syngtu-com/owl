// @author Andersen
// 预设只替换展示字段。服务器、授权能力、帮助入口和未知服务商均沿用宿主提供的值。
import { msg } from "./state";
import type { Provider } from "../platform/contracts";

export function mailProvider(preset: Provider): Provider {
  switch (preset.id) {
    case "qq":
      return {
        ...preset,
        name: msg("providers.qq"),
        hint: msg("providers.qqHint"),
      };
    case "163":
      return {
        ...preset,
        name: msg("providers.netease163"),
        hint: msg("providers.neteaseHint"),
      };
    case "126":
      return {
        ...preset,
        name: msg("providers.netease126"),
        hint: msg("providers.neteaseHint"),
      };
    case "yeah":
      return {
        ...preset,
        name: msg("providers.yeah"),
        hint: msg("providers.neteaseHint"),
      };
    case "gmail":
      return { ...preset, hint: msg("providers.gmailHint") };
    case "outlook":
      return { ...preset, hint: msg("providers.outlookHint") };
    case "m365":
      return { ...preset, hint: msg("providers.m365Hint") };
    case "icloud":
      return {
        ...preset,
        name: msg("providers.icloud"),
        hint: msg("providers.icloudHint"),
      };
    case "yahoo":
      return {
        ...preset,
        name: msg("providers.yahoo"),
        hint: msg("providers.yahooHint"),
      };
    case "tencent":
      return {
        ...preset,
        name: msg("providers.tencent"),
        hint: msg("providers.tencentHint"),
      };
    case "aliyun":
      return {
        ...preset,
        name: msg("providers.aliyun"),
        hint: msg("providers.aliyunHint"),
      };
    case "feishu":
      return {
        ...preset,
        name: msg("providers.feishu"),
        hint: msg("providers.feishuHint"),
      };
    case "custom":
      return {
        ...preset,
        name: msg("providers.custom"),
        hint: msg("providers.customHint"),
      };
    default:
      return preset;
  }
}

// 模型预设沿用存量名称作为协议标识，显示名不参与保存、凭据复用和计费。
export function modelName(id: string) {
  switch (id) {
    case "自定义":
      return msg("providers.customModel");
    case "豆包":
      return msg("providers.doubao");
    case "通义千问":
      return msg("providers.qwen");
    default:
      return id;
  }
}

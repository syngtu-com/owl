// 头像和图标只使用本机数据。@author Andersen
export function avatarColor(name: string) {
  const hue = [205, 257, 24, 161, 350, 225][(name.codePointAt(0) ?? 0) % 6];
  return { background: "hsla(" + hue + ",52%,53%,.22)" };
}

// 仅映射随包发布的服务商图标，账号信息绝不用于外部请求。
const icons = import.meta.glob("../../../../assets/mail/*.svg", {
  eager: true,
  import: "default",
}) as Record<string, string>;
export function providerIcon(id = "custom") {
  const name = id === "m365" ? "outlook" : id;
  return (
    icons["../../../../assets/mail/" + name + ".svg"] ??
    icons["../../../../assets/mail/custom.svg"]
  );
}

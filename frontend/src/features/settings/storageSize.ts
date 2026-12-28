// 本地存储统一采用二进制单位，参数为字节。@author Andersen
export function storageSize(n: number) {
  if (!n) return "0 B";
  const i = Math.min(3, Math.floor(Math.log2(n) / 10));
  return (
    (n / 1024 ** i).toFixed(i ? 1 : 0) + " " + ["B", "KiB", "MiB", "GiB"][i]
  );
}

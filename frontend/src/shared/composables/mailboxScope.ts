// 邮箱范围只负责展示，查看、规则和授权各自保留宿主定义的选择语义。@author Andersen
import { computed } from "vue";
import { initial, msg, type Account } from "../../bridge";

// 已启用的邮箱决定主视图和自动化规则可用的范围。
export const enabledAccounts = computed(
  () => initial.value?.accounts.filter((a) => a.enabled) ?? [],
);
export const visibleAccounts = computed(() =>
  enabledAccounts.value.filter((a) => a.visible),
);
// 只在有效邮箱集合变化时重置列表，避免刷新状态导致翻页丢失。
export const viewKeys = computed(() =>
  JSON.stringify(visibleAccounts.value.map((a) => a.key)),
);

// 全局授权包含未来邮箱，不能用当前视图的数量描述。
export const globalAccountsLabel = () =>
  msg("ui.shared.allAccountsIncludingFutureOnes");

// 规则的全部模式即使只有一个可用邮箱也不等同于指定该邮箱。
export function allAccountsLabel(count: number) {
  return msg("accounts.all", { count });
}

// 仅明确的全选模式使用「全部」，不根据数组长度推测权限。
export function mailboxLabel(
  accounts: readonly Pick<Account, "email">[],
  all = false,
) {
  const count = accounts.length;
  if (!count) return msg("ui.shared.noAccountsSelected");
  if (count === 1) return accounts[0].email;
  return all ? allAccountsLabel(count) : msg("accounts.selected", { count });
}

export const viewLabel = computed(() =>
  visibleAccounts.value.length
    ? mailboxLabel(visibleAccounts.value, !!initial.value?.all)
    : msg("ui.shared.noAvailableAccounts"),
);

// The first visit initializes the example board. On restart, dismissing the
// create dialog leaves the last board active without adding another board.
export async function openCurrentBoard(page) {
  await page.getByRole("button", { name: "新建画布", exact: true }).click()
  const dialog = page.getByRole("dialog").filter({ has: page.getByPlaceholder("画布名称") })
  await dialog.getByRole("button", { name: "取消", exact: true }).click()
  await page.getByText("已保存", { exact: true }).waitFor()
}

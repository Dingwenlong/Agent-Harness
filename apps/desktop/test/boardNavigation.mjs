// The first visit initializes the example board. On restart, dismissing the
// create dialog leaves the last board active without adding another board.
export async function openCurrentBoard(page) {
  const project = page.getByRole("button", {name:"项目 · 个人项目", exact:true})
  if (await project.getAttribute("aria-expanded") !== "true") await project.click()
  await page.getByRole("button", {name:/^(启用|新建)画布 · 个人项目$/}).click()
  const dialog = page.getByRole("dialog").filter({ has: page.getByPlaceholder("画布名称") })
  await dialog.getByRole("button", { name: "取消", exact: true }).click()
  await page.getByText("已保存", { exact: true }).waitFor()
}

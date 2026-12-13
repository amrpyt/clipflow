import { expect, test } from "@playwright/test";
import { mockApplication } from "./isolatedHarness";

test("local editor restores and saves its draft, rejects malformed imports", async ({ page }) => {
  await mockApplication(page);

  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  const name = page.getByTestId("template-name-input");
  await name.fill("مسودة تجربة المتصفح");
  await page.getByRole("button", { name: "الكليبس" }).click();
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  await expect(name).toHaveValue("مسودة تجربة المتصفح");
  await page.reload();
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  await expect(page.getByText("توجد مسودة محفوظة تلقائياً لهذا القالب. هل تريد استعادتها؟")).toBeVisible();
  await page.getByRole("button", { name: "استعادة" }).click();
  await expect(name).toHaveValue("مسودة تجربة المتصفح");

  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/تم حفظ النسخة بنجاح/)).toBeVisible();
  await page.reload();
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  await expect(page.getByTestId("template-name-input")).toHaveValue("مسودة تجربة المتصفح");

  await page.getByTestId("toolbar-more-btn").click();
  await page.locator('input[type="file"][accept="application/json,.json"]').setInputFiles({
    name: "broken.json",
    mimeType: "application/json",
    buffer: Buffer.from('{"schemaVersion":2,"layers":[]}'),
  });
  await expect(page.getByText(/ملف القالب غير مكتمل/)).toBeVisible();
  await expect(page.getByTestId("template-name-input")).toHaveValue("مسودة تجربة المتصفح");
  expect(errors).toEqual([]);
});

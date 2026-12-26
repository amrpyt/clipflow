import { deflateSync } from "node:zlib";
import { expect, test } from "@playwright/test";
import { mockApplication } from "./isolatedHarness";

test("local editor restores and saves its draft, rejects malformed imports", async ({ page }) => {
  await mockApplication(page);

  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await page.getByTestId("open-template-studio-btn").click();
  const name = page.getByTestId("template-name-input");
  await name.fill("مسودة تجربة المتصفح");
  await page.getByTestId("back-to-studio-btn").click();
  await page.getByTestId("open-template-studio-btn").click();
  await expect(name).toHaveValue("مسودة تجربة المتصفح");
  await page.reload();
  await page.getByTestId("open-template-studio-btn").click();
  await expect(page.getByText("توجد مسودة محفوظة تلقائياً لهذا القالب. هل تريد استعادتها؟")).toBeVisible();
  await page.getByRole("button", { name: "استعادة" }).click();
  await expect(name).toHaveValue("مسودة تجربة المتصفح");

  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/تم حفظ النسخة بنجاح/)).toBeVisible();
  await page.reload();
  await page.getByTestId("open-template-studio-btn").click();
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

function createHollowFramePng(width: number, height: number, border: number): Buffer {
  // Minimal valid RGBA PNG generator with opaque gold border and transparent center.
  const crcTable = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    crcTable[i] = c >>> 0;
  }
  const crc32 = (buf: Buffer) => {
    let c = 0xffffffff;
    for (const byte of buf) c = crcTable[(c ^ byte) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type: string, data: Buffer) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length, 0);
    const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body), 0);
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const row = y * (1 + width * 4);
    raw[row] = 0;
    for (let x = 0; x < width; x++) {
      const isBorder = x < border || x >= width - border || y < border || y >= height - border;
      if (isBorder) {
        const px = row + 1 + x * 4;
        raw[px] = 212;
        raw[px + 1] = 175;
        raw[px + 2] = 55;
        raw[px + 3] = 255;
      }
    }
  }
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

test("transparent hollow PNG overlay passes center clicks and resize handles to video below", async ({ page }) => {
  await mockApplication(page);
  const framePng = createHollowFramePng(160, 90, 8);
  await page.route("**/api/assets/*/file", (route) =>
    route.fulfill({ contentType: "image/png", body: framePng }),
  );

  await page.goto("/");
  await page.getByTestId("open-template-studio-btn").click();
  await page.getByTestId("upload-logo-input").setInputFiles({
    name: "hollow-frame.png",
    mimeType: "image/png",
    buffer: framePng,
  });

  const layerItems = page.locator('[data-testid^="layer-item-"]');
  await expect(layerItems).toHaveCount(2);
  // Display order is top-to-bottom: [0] = PNG overlay, [1] = sourceVideo
  const overlayLayerId = (await layerItems.nth(0).getAttribute("data-testid"))!.replace("layer-item-", "");
  const videoLayerId = (await layerItems.nth(1).getAttribute("data-testid"))!.replace("layer-item-", "");

  // Expand overlay to full canvas (100% width, centered) so it covers the video & its corner handles.
  await layerItems.nth(0).click();
  await page.getByTestId("inspector-tab-transform").click();
  await page.getByTestId("fit-canvas-btn").click();
  await page.getByTestId("inspector-tab-appearance").click();

  // Wait for PNG image alpha sampling to complete.
  await page.waitForTimeout(250);

  const stage = page.getByTestId("editor-canvas-stage");
  const stageBox = (await stage.boundingBox())!;

  // 1. Clicking dead center (transparent hole) MUST select sourceVideo underneath, NOT the overlay!
  await page.mouse.click(stageBox.x + stageBox.width * 0.5, stageBox.y + stageBox.height * 0.5);
  await expect(page.getByTestId(`layer-item-${videoLayerId}`)).toHaveClass(/border-accent-500/);

  // 2. Make video 75% wide so corner handle sits strictly inside the transparent center hole.
  await page.getByTestId("inspector-tab-transform").click();
  const widthInput = page.getByLabel("Width (%)");
  await widthInput.fill("75");
  await widthInput.blur();

  // 3. Drag bottom-right resize handle of sourceVideo underneath the full-canvas overlay.
  const handleBox = (await page.getByTestId(`resize-handle-${videoLayerId}`).boundingBox())!;
  const hx = handleBox.x + handleBox.width / 2;
  const hy = handleBox.y + handleBox.height / 2;
  await page.mouse.move(hx, hy);
  await page.mouse.down();
  await page.mouse.move(hx - 40, hy - 20, { steps: 5 });
  await page.mouse.up();
  await expect(page.getByTestId(`layer-item-${videoLayerId}`)).toHaveClass(/border-accent-500/);
  const updatedWidth = Number(await widthInput.inputValue());
  expect(updatedWidth).toBeLessThan(70);

  // 4. Clicking the opaque top gold border MUST select the overlay PNG layer.
  await page.mouse.click(stageBox.x + stageBox.width * 0.5, stageBox.y + 4);
  await expect(page.getByTestId(`layer-item-${overlayLayerId}`)).toHaveClass(/border-accent-500/);
});

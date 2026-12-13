import { expect, test } from "@playwright/test";
import { mockApplication } from "./isolatedHarness";

const url = "https://www.youtube.com/watch?v=MockClip123";
test("clip frame, range, final still and return", async ({ page }, info) => {
  await mockApplication(page);
  const calls: any[] = [];
  await page.route("**/api/editor/preview", route => {
    calls.push(route.request().postDataJSON());
    return route.fulfill({ contentType: "image/png", body: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL/nwAAAABJRU5ErkJggg==","base64") });
  });
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(url);
  await page.getByTestId("row-from-0").fill("00:01.25");
  await page.getByTestId("row-to-0").fill("00:02.75");
  await page.getByTestId("edit-frame-0").click({ timeout: 3000 });
  const time = page.getByLabel("وقت اللقطة بالثواني");
  await expect(time).toHaveValue("2");
  await time.fill("2.75");
  const capture = page.getByRole("button",{name:"معاينة لقطة من الفيديو"});
  await expect(capture).toBeDisabled();
  expect(calls).toHaveLength(0);
  await time.fill("1.5");
  await capture.click();
  await expect(page.getByTestId("source-frame")).toBeVisible();
  expect(calls[0]).toMatchObject({sampleUrl:url,atSec:1.5,raw:true});
  await page.getByRole("button",{name:"معاينة النتيجة النهائية"}).click();
  await expect(page.getByTestId("authoritative-preview-img")).toBeVisible();
  expect(calls[1]).toMatchObject({sampleUrl:url,atSec:1.5,raw:false});
  await time.fill("2");
  await expect(page.getByTestId("authoritative-preview-img")).toHaveCount(0);
  await expect(page.getByTestId("source-frame")).toHaveCount(0);
  for (const width of [1366,1024,1093]) {
    await page.setViewportSize({width,height:768});
    await page.screenshot({path:info.outputPath("editor-"+width+".png"),fullPage:true});
    expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  }
  await page.setViewportSize({width:1366,height:768});
  await page.evaluate(() => { document.documentElement.style.zoom = "125%"; });
  await page.screenshot({path:info.outputPath("zoom.png"),fullPage:true});
  expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(1366);
  await page.getByRole("button",{name:"الكليبس"}).click();
  await expect(page.getByTestId("row-url-0")).toHaveValue(url);
});

test("500 job queue", async ({page},info)=>{
  await mockApplication(page);
  await page.route("**/api/jobs",route=>route.fulfill({json:Array.from({length:500},(_,i)=>({
    id:String(i),startSec:0,endSec:12,title:"Video "+i,stage:i?"done":"rendering",progress:i?1:0.5,createdAt:new Date().toISOString(),statusMessage:"",url,
  }))}));
  await page.goto("/");
  await page.getByTestId("row-url-0").waitFor();
  const start = Date.now();
  await page.getByRole("button",{name:/المهام والنشر/}).click();
  await page.getByText("Video 0",{exact:true}).waitFor({timeout:5000});
  console.log("queue ms",Date.now()-start,"nodes",await page.locator("*").count());
  await page.screenshot({path:info.outputPath("queue.png")});
  await expect(page.getByText("Video 499",{exact:true})).toHaveCount(0);
  await page.getByRole("button",{name:"التالي",exact:true}).click();
  await expect(page.getByText("Video 25",{exact:true})).toBeVisible();
});

test("failed queue is retryable",async ({page})=>{
  await mockApplication(page);
  let failed=true;
  await page.route("**/api/jobs",route=>route.fulfill({status:failed?500:200,json:[]}));
  await page.goto("/");
  await page.getByRole("button",{name:/المهام والنشر/}).click();
  failed=false;
  await page.getByRole("button",{name:"إعادة تحميل المهام"}).click({timeout:3000});
  await expect(page.getByText("مفيش فيديوهات قيد التجهيز دلوقتي")).toBeVisible();
});

test("missed events resync without overwriting newer progress",async ({page})=>{
  await mockApplication(page);
  let count=0;
  let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  await page.route("**/api/jobs",async route=>{
    if (++count === 2) await gate;
    await route.fulfill({json:[{id:"a",title:"Sample",stage:"rendering",progress:0.1,statusMessage:"Old",createdAt:new Date().toISOString()}]});
  });
  await page.goto("/");
  await page.getByRole("button",{name:/المهام والنشر/}).click();
  await expect(page.getByText("Sample")).toBeVisible();
  await page.evaluate(()=>(window as any).sendJobEvent({resync:true}));
  await expect.poll(()=>count).toBe(2);
  await page.evaluate(()=>(window as any).sendJobEvent({jobId:"a",stage:"rendering",progress:0.9,statusMessage:"Latest"}));
  const loaded=page.waitForResponse("**/api/jobs");
  release();
  await loaded;
  await expect(page.getByText("Old",{exact:true})).toHaveCount(0);
  await expect(page.getByText("Latest")).toBeVisible();
});

test("preview failure, retry and changing source",async ({page})=>{
  await mockApplication(page);
  let count=0;
  await page.route("**/api/editor/preview",async route=>{
    if (++count === 1) return route.fulfill({status:400,json:{error:"unavailable"}});
    await route.fulfill({contentType:"image/png",body:Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL/nwAAAABJRU5ErkJggg==","base64")});
  });
  await page.goto("/");
  await page.getByRole("button",{name:"شكل الفيديو"}).click();
  const field=page.getByLabel("رابط فيديو المعاينة");
  await field.fill(url);
  const btn=page.getByRole("button",{name:"معاينة لقطة من الفيديو"});
  await btn.click();
  await expect(page.getByText(/تعذر تحميل اللقطة/)).toBeVisible();
  await btn.click();
  await expect(page.getByTestId("source-frame")).toBeVisible();
  await field.clear();
  await expect(page.getByTestId("source-frame")).toHaveCount(0);
});

test("batch cards collapse without losing values and use selected template",async ({page})=>{
  const backend=await mockApplication(page);
  await page.goto("/");
  await page.getByRole("button",{name:"شكل الفيديو"}).click();
  await page.getByTestId("template-name-input").fill("قالب التجربة");
  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/تم حفظ النسخة بنجاح/)).toBeVisible();
  await page.getByRole("button",{name:"الكليبس"}).click();
  await page.getByTestId("row-url-0").fill(url);
  await page.getByTestId("row-from-0").fill("00:01");
  await page.getByTestId("row-to-0").fill("00:04");
  await page.getByTestId("row-template-0").selectOption(backend.compositions[0].templateId);
  await page.getByTestId("add-another-row-btn").click();
  await page.getByTestId("fold-0").click({timeout:2000});
  await expect(page.getByTestId("row-url-0")).toBeHidden();
  await page.getByTestId("fold-0").click();
  await expect(page.getByTestId("row-url-0")).toHaveValue(url);
  await page.getByTestId("edit-frame-0").click();
  await expect(page.getByTestId("template-name-input")).toHaveValue("قالب التجربة");
  await page.setViewportSize({width:1024,height:768});
  await page.getByRole("button",{name:"خصائص العنصر"}).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("opacity-input")).toBeVisible();
});

test("return preserves manual source and keyboard saves latest edit",async ({page})=>{
  const backend=await mockApplication(page);
  await page.goto("/");
  await page.getByRole("button",{name:"شكل الفيديو"}).click();
  await page.getByLabel("رابط فيديو المعاينة").fill(url);
  await page.getByLabel("وقت اللقطة بالثواني").fill("3.125");
  await page.getByRole("button",{name:/المهام والنشر/}).click();
  await page.getByRole("button",{name:"شكل الفيديو"}).click();
  expect(await page.getByLabel("رابط فيديو المعاينة").inputValue()).toBe(url);
  await expect(page.getByLabel("وقت اللقطة بالثواني")).toHaveValue("3.125");
  await page.getByTestId("template-name-input").fill("آخر اسم");
  await page.keyboard.press("Control+s");
  await expect.poll(()=>backend.compositions[0]?.name,{timeout:2000}).toBe("آخر اسم");
});

test("unsaved new template cannot silently be replaced",async ({page})=>{
  await mockApplication(page);
  await page.goto("/");
  await page.getByRole("button",{name:"شكل الفيديو"}).click();
  await page.getByTestId("template-name-input").fill("مسودة مهمة");
  let message="";
  page.once("dialog", async dialog=>{ message=dialog.message(); await dialog.dismiss(); });
  await page.getByTestId("quick-new-template-btn").click();
  expect(message).toContain("فقد");
  await expect(page.getByTestId("template-name-input")).toHaveValue("مسودة مهمة");
});

test("opening an unbound clip protects the existing new draft",async ({page})=>{
  await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(url);
  await page.getByTestId("row-from-0").fill("00:01");
  await page.getByTestId("row-to-0").fill("00:04");
  await page.getByRole("button",{name:"شكل الفيديو"}).click();
  await page.getByTestId("template-name-input").fill("مسودة قبل فتح المقطع");
  await page.getByRole("button",{name:"الكليبس"}).click();
  page.once("dialog", dialog=>dialog.accept());
  await page.getByTestId("edit-frame-0").click();
  await expect(page.getByRole("button",{name:"استعادة"})).toBeVisible();
  await expect(page.getByTestId("template-name-input")).toBeHidden({timeout:1500});
  await page.getByRole("button",{name:"استعادة"}).click();
  await expect(page.getByTestId("template-name-input")).toHaveValue("مسودة قبل فتح المقطع");
});

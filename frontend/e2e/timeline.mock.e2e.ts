import { test, expect } from "@playwright/test";
import { mockApplication } from "./isolatedHarness";

const url = "https://www.youtube.com/live/WWhZHBF8hJw?si=vx-_J0wIzd9De7-U";
const id = "WWhZHBF8hJw";

test("archived live recovers duration, seeks without moving trim, reuses real audio", async ({page}) => {
  let audioRequests=0, analyses=0;
  await mockApplication(page,{onAnalyze:async route=>{
    analyses++;
    await route.fulfill({json:{metadata:{url,videoId:id,durationSec:0,title:"archive",channel:"test"},transcript:[]}});
  }});
  await page.route("https://www.youtube-nocookie.com/embed/**", route=>route.fulfill({
    contentType:"text/html", body:`<script>
    onmessage=e=>{
      const m=JSON.parse(e.data);
      const send=info=>parent.postMessage(JSON.stringify({event:'infoDelivery',info}),'*');
      if(m.event==='listening') send({duration:11759,videoData:{video_id:'WWhZHBF8hJw',isLive:false}});
      if(m.func==='seekTo') send({currentTime:m.args[0],playerState:2});
    }</script>`
  }));
  await page.route("**/api/videos/waveform",async route=>{
    audioRequests++;
    await route.fulfill({json:{peaks:[0,0.2,0.85,1],durationSec:11759}});
  });
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(url);
  await page.getByTestId("row-timeline-btn-0").click();
  const track=page.getByTestId("waveform-track");
  await expect(track).toBeVisible({timeout:5000});
  await expect(page.getByTestId("timeline-handle-end")).toHaveAttribute("aria-valuemax","11759");
  const left = await page.getByTestId("timeline-handle-start").boundingBox();
  const right = await page.getByTestId("timeline-handle-end").boundingBox();
  expect(left!.x + left!.width).toBeLessThanOrEqual(right!.x);
  await expect(page.getByTestId("waveform-bar")).toHaveCount(4);
  const end=page.getByTestId("row-to-0");
  await expect(end).toHaveValue("02:00");
  await track.click();
  await expect(page.getByTestId("playhead")).toHaveAttribute("data-second",/^58\d\d/);
  await expect(end).toHaveValue("02:00");
  await page.getByTestId("trim-start-here").click();
  await expect(page.getByTestId("row-from-0")).not.toHaveValue("00:00");
  await page.getByTestId("row-timeline-btn-0").click();
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("waveform-bar")).toHaveCount(4);
  expect([analyses,audioRequests]).toEqual([1,1]);
});

test("no fake bars on unavailable audio; retry loads waveform", async ({page})=>{
  await mockApplication(page);
  await page.route("https://www.youtube-nocookie.com/**",r=>r.abort());
  let tries=0;
  await page.route("**/api/videos/waveform",r=>++tries===1?r.fulfill({status:400,json:{error:"unavailable"}}):r.fulfill({json:{durationSec:12.5,peaks:[0,1]}}));
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(url);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("retry-audio")).toBeVisible({timeout:4000});
  await expect(page.getByTestId("waveform-bar")).toHaveCount(0);
  await page.getByTestId("retry-audio").click();
  await expect(page.getByTestId("waveform-bar")).toHaveCount(2);
});

test("switching to the matching local recording keeps a valid cut", async ({page}) => {
  await mockApplication(page);
  await page.route("**/api/videos/waveform", r => r.fulfill({status:400,json:{error:"unavailable"}}));
  await page.route("**/api/local/pick-video", r => r.fulfill({json:{
    filePath:"D:/recording.mp4",fileName:"recording.mp4",durationSec:12.5,peaks:[0,1,0],previewId:"selected",
  }}));
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(url);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("retry-audio")).toBeVisible();
  await page.getByTestId("row-to-0").fill("00:07");
  await page.getByRole("button",{name:"استخدم ملف من جهازك"}).click();
  await expect(page.locator('video[src="/api/local/preview/selected"]')).toBeVisible();
  await expect(page.getByTestId("row-to-0")).toHaveValue("00:07");
  await expect(page.getByTestId("waveform-bar")).toHaveCount(3);
});

import type { Component } from 'solid-js';
import ScreenshotGallery from '../../components/ScreenshotGallery';

const ScreenshotsPage: Component = () => (
  <div class="page screenshots-page">
    <section class="panel screenshots-panel" aria-label="Screenshots from all instances">
      <ScreenshotGallery />
    </section>
  </div>
);

export default ScreenshotsPage;

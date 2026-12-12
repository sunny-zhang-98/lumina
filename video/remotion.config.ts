import {Config} from '@remotion/cli/config';

// 输出设置：1080p / 30fps 为主片基准
Config.setVideoImageFormat('jpeg');
Config.setOverwriteOutput(true);
Config.setCodec('h264');
Config.setPixelFormat('yuv420p');
Config.setCrf(18);

// 把 npm 安装的 cocos2d-html5 引擎核心拷贝到 public/engine，
// index.html 按序加载这些文件（引擎是全局 cc.* 命名空间，不走 Vite 打包）。
const fs = require('fs');
const path = require('path');

const src = path.join(__dirname, '..', 'node_modules', 'cocos2d-html5');
const dest = path.join(__dirname, '..', 'public', 'engine');

if (!fs.existsSync(path.join(src, 'lib'))) {
  console.error('[copy-engine] 未找到 node_modules/cocos2d-html5，请先 npm install');
  process.exit(1);
}

fs.rmSync(dest, { recursive: true, force: true });
fs.mkdirSync(dest, { recursive: true });

fs.copyFileSync(path.join(src, 'cocos2d.js'), path.join(dest, 'cocos2d.js'));
fs.cpSync(path.join(src, 'lib'), path.join(dest, 'lib'), { recursive: true });

// 引擎自带 resLoader 的空资源 stub（index.html 的 baseCfg.resPath 指向它，避免 404）
fs.writeFileSync(path.join(dest, 'boot-stub.js'), '/* cocos-utils resLoader stub, intentionally empty */\n');

console.log('[copy-engine] 引擎文件已就绪: public/engine/lib');

// The apps a session's folder can run on a simulator or an emulator: its Expo and React Native apps, the targets of its
// Xcode projects, the modules of its Gradle ones.
import { existsSync, readdirSync, readFileSync, statSync, type Dirent } from 'node:fs';
import path from 'node:path';
import type { AppKind, FoundApp } from '../shared/simulator-app.ts';
import { appModules } from './android-apps.ts';
import { asJson, asString } from './json.ts';

const MAX_DEPTH = 3;
const MAX_FOLDERS = 1000;
const MAX_APPS = 60;
const MAX_FILE = 20 * 1024 * 1024;
const SKIPPED = new Set(['node_modules', 'Pods', 'DerivedData', 'build', 'dist', 'out', 'vendor', 'target']);

export interface IosApp extends FoundApp {
  /** the folder of its package.json, or of its Xcode project */
  root: string;
  /** the folder of its Xcode project: `root`, or its `ios`, maybe not written yet (Expo) */
  native: string;
  /** the target Xcode builds, or Gradle's module; '' until the project is written */
  target: string;
}

/** A plain file of a reasonable size, or null: a link could lead anywhere, an endless file included. */
function readPlain(folder: string, entries: readonly Dirent[], name: string): string | null {
  if (!entries.some((entry) => entry.name === name && entry.isFile())) return null;
  const file = path.join(folder, name);
  try { return statSync(file).size <= MAX_FILE ? readFileSync(file, 'utf8') : null; } catch { return null; }
}

const parsed = (text: string | null) => { try { return asJson(JSON.parse(text ?? '')); } catch { return asJson(null); } };
const entriesOf = (folder: string): Dirent[] => { try { return readdirSync(folder, { withFileTypes: true }); } catch { return []; } };

/** The iOS app targets of an Xcode project file, in its order: no extension, watch app, test, nor app of the Mac alone. */
export function appTargets(project: string): string[] {
  if (/SDKROOT = macosx;/.test(project) && !/SDKROOT = "?(?:iphoneos|auto)"?;/.test(project)) return [];
  return [...project.matchAll(/isa = PBXNativeTarget;([\s\S]*?)productType = "([^"]+)";/g)]
    .filter((match) => match[2] === 'com.apple.product-type.application')
    .flatMap((match) => /\bname = (?:"([^"]+)"|([^;]+));/.exec(match[1])?.slice(1).filter(Boolean) ?? []);
}

/** The Xcode project of a folder and its app targets. */
export function projectIn(folder: string): { project: string; targets: string[] } | null {
  const project = entriesOf(folder).find((entry) => entry.isDirectory() && entry.name.endsWith('.xcodeproj') && entry.name !== 'Pods.xcodeproj');
  if (!project) return null;
  const file = path.join(folder, project.name);
  return { project: file, targets: appTargets(readPlain(file, entriesOf(file), 'project.pbxproj') ?? '') };
}

/** Whether React Native comes to a project as Swift packages (its default since 0.89) rather than by CocoaPods, whose Podfile stays there unused. */
export function usesSwiftPackages(folder: string): boolean {
  const project = projectIn(folder)?.project;
  return !!project && /XCLocalSwiftPackageReference;\s*relativePath = "?build\/generated\//.test(readPlain(project, entriesOf(project), 'project.pbxproj') ?? '');
}

/** What xcodebuild opens in a folder: its workspace when it has one (CocoaPods; React Native leaves it behind when it turns to Swift packages), else its project. */
export function xcodeArguments(folder: string): string[] | null {
  const workspace = entriesOf(folder).find((entry) => entry.isDirectory() && entry.name.endsWith('.xcworkspace'));
  if (workspace && !usesSwiftPackages(folder)) return ['-workspace', path.join(folder, workspace.name)];
  const found = projectIn(folder);
  return found && ['-project', found.project];
}

/** The apps under a folder, those nearest its top first. */
export function findApps(folder: string): IosApp[] {
  const apps: IosApp[] = [];
  let level = [folder], read = 0;
  const idOf = (root: string, target: string) => `${path.relative(folder, root) || '.'}:${target}`;
  for (let depth = 0; depth <= MAX_DEPTH && level.length; depth++) {
    const next: string[] = [];
    for (const root of level) {
      if (++read > MAX_FOLDERS || apps.length >= MAX_APPS) return apps;
      const entries = entriesOf(root);
      const script = scriptApp(root, entries);
      if (script) apps.push({ ...script, id: idOf(root, script.kind) });
      else {
        for (const target of projectIn(root)?.targets ?? []) apps.push({ id: idOf(root, target), name: target, kind: 'xcode', root, native: root, target });
        for (const module of appModules(root)) apps.push({ id: idOf(root, `gradle:${module}`), name: module && module !== 'app' ? module : path.basename(root), kind: 'gradle', root, native: root, target: module });
      }
      for (const entry of entries) {
        if (entry.isDirectory() && !entry.name.startsWith('.') && !SKIPPED.has(entry.name) && !/\.(?:xcodeproj|xcworkspace)$/.test(entry.name) && !(script && ['ios', 'android'].includes(entry.name))) next.push(path.join(root, entry.name));
      }
    }
    level = next;
  }
  return apps;
}

/** The Expo or React Native app a folder is, by its package.json: a package that only depends on one (a monorepo's top) is none. */
function scriptApp(root: string, entries: readonly Dirent[]): Omit<IosApp, 'id'> | null {
  const manifest = parsed(readPlain(root, entries, 'package.json'));
  const dependencies = { ...asJson(manifest.dependencies), ...asJson(manifest.devDependencies) };
  const settings = asJson(parsed(readPlain(root, entries, 'app.json')));
  const configured = 'expo' in settings || entries.some((entry) => entry.isFile() && /^app\.config\.[cm]?[jt]s$/.test(entry.name));
  const native = path.join(root, 'ios');
  const kind: AppKind | null = 'expo' in dependencies && configured ? 'expo' : 'react-native' in dependencies && (existsSync(path.join(native, 'Podfile')) || projectIn(native)?.targets.length || appModules(path.join(root, 'android')).length) ? 'react-native' : null;
  if (!kind) return null;
  const target = projectIn(native)?.targets[0] ?? '';
  const name = asString(asJson(settings.expo).name) || asString(settings.displayName) || target || asString(manifest.name) || path.basename(root);
  return { name: name.slice(0, 80), kind, root, native, target };
}

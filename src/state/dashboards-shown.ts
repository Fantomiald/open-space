import type { Dashboard } from '../../shared/dashboards.ts';
import type { DeviceScope } from '../../shared/devices.ts';
import { isLimited } from './scope.ts';

interface DashboardsState { scope: DeviceScope | null; mods: readonly unknown[] | null; preferences: { dashboards?: readonly Dashboard[] } }

export const dashboardsShown = ({ scope, mods, preferences }: DashboardsState) =>
  !!mods?.length || (!isLimited(scope) && !!preferences.dashboards?.length);

export const dashboardsClosed = (state: DashboardsState) =>
  !dashboardsShown(state) && (state.mods !== null || isLimited(state.scope));

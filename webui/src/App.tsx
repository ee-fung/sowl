import { For, Show } from 'solid-js';
import { HouseIcon, SettingsIcon } from './icons';
import { navigate, route } from './router';
import { toasts } from './toast';
import { DashboardView } from './views/DashboardView';
import { HomeView } from './views/HomeView';
import { LogsView } from './views/LogsView';
import { SettingsView } from './views/SettingsView';

export function App() {
  const showNav = () => route() === 'home' || route() === 'settings';

  return (
    <div class={`app-shell ${showNav() ? '' : 'no-nav'}`}>
      <main class="app-main">
        <Show when={route() === 'home'}>
          <HomeView />
        </Show>
        <Show when={route() === 'settings'}>
          <SettingsView />
        </Show>
        <Show when={route() === 'logs'}>
          <LogsView />
        </Show>
        <Show when={route() === 'dashboard'}>
          <DashboardView />
        </Show>
      </main>

      <div class="toast-stack" aria-live="polite">
        <For each={toasts()}>
          {(item) => <div class="toast" role="status">{item.text}</div>}
        </For>
      </div>

      <Show when={showNav()}>
        <nav class="bottom-nav" aria-label="主导航">
          <button
            type="button"
            class={`nav-tab ${route() === 'home' ? 'active' : ''}`}
            aria-current={route() === 'home' ? 'page' : undefined}
            onClick={() => navigate('home')}
          >
            <HouseIcon />
            <span>首页</span>
          </button>
          <button
            type="button"
            class={`nav-tab ${route() === 'settings' ? 'active' : ''}`}
            aria-current={route() === 'settings' ? 'page' : undefined}
            onClick={() => navigate('settings')}
          >
            <SettingsIcon />
            <span>设置</span>
          </button>
        </nav>
      </Show>
    </div>
  );
}

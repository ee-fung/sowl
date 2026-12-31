import { render } from 'solid-js/web';
import { App } from './App';
import { initRouter } from './router';
import { initTheme } from './theme';
import './styles.css';

initTheme();
initRouter();

const root = document.getElementById('root');
if (root) {
  render(() => <App />, root);
}

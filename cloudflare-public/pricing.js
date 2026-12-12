const picker = document.querySelector('.plan-select');
const select = picker.querySelector('select');
const narrow = matchMedia('(max-width: 920px)');
function showPlans(){
  picker.hidden = !narrow.matches;
  for(const cell of document.querySelectorAll('.matrix tr > :not(:first-child)')){
    cell.hidden = narrow.matches && cell.cellIndex + 1 !== Number(select.value);
  }
  for(const heading of document.querySelectorAll('.matrix .group th'))heading.colSpan=narrow.matches?2:6;

}
select.addEventListener('change',showPlans);
narrow.addEventListener('change',showPlans);
showPlans();

const periodBar = document.querySelector('.period-bar');
const periods = periodBar.querySelectorAll('button');
const prices = ['monthly-price','yearly-price'].map(id => document.getElementById(id));
const headings = document.querySelectorAll('.plan b');
const amounts = document.querySelectorAll('.amount');
const details = [...document.querySelectorAll('.tier small')];
const descriptions = details.map(item => item.textContent);
function setPeriod(index) {
  const yearly = index === 1;
  periods.forEach((button,i) => button.setAttribute('aria-pressed',String(i === index)));
  headings.forEach((heading,i) => {
    const col = heading.closest('th').cellIndex;
    const value = prices[index].cells[col].textContent;
    heading.textContent = value === 'Free' ? '£0' : value;
    if(value !== 'Custom'){
      const unit = document.createElement('span');
      unit.textContent = yearly ? ' / year' : ' / month';
      heading.append(unit);
    }
    amounts[i].replaceChildren(...Array.from(heading.childNodes,node=>node.cloneNode(true)));
    if(!details[i])return;
    const discounted = yearly && value !== 'Free';
    details[i].classList.toggle('saving',discounted);
    if(discounted){
      const saving = 12 * Number(prices[0].cells[col].textContent.slice(1)) - Number(value.slice(1));
      details[i].textContent = 'Save £' + saving + (i===3?' · Five users':' · Billed yearly');
    }else details[i].textContent = descriptions[i];
  });
  periodBar.querySelector('[role=status]').textContent = yearly
    ? 'Two months free on Pro and Business' : 'Get two months free with yearly billing';
}
document.getElementById('enterprise-link').addEventListener('click',()=>{
  if(narrow.matches){select.value='6';showPlans()}
});
periods.forEach((button,i) => button.addEventListener('click',()=>setPeriod(i)));
prices.forEach(row => row.hidden = true);
periodBar.hidden = false;
const byok = document.getElementById('byok');
if (location.hash === '#byok') byok.open = true;
document.querySelectorAll('a[href="#byok"]').forEach(link => {
  link.addEventListener('click', () => { byok.open = true; });
});
